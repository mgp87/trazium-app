//! Cutting a cassette from a run, and listing them.
//!
//! A cassette is built from a run that already happened: its events carry, for
//! every node, the request it was given (`step.started`, which logs the config
//! and the input) and the output it produced (`step.completed`). Pair those and
//! you have a recording the engine can replay without executing anything.
//!
//! It is built from the log rather than captured by a special mode, which has
//! one consequence worth stating: the log is redacted, so a cassette of a
//! workflow that pipes a secret as data between steps would key on the masked
//! value. That is unusual — secrets are config, not data — and a cassette is a
//! test fixture, not a vault, so this is the right trade rather than a gap.

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::collections::BTreeMap;
use std::sync::Arc;
use trazium_core::payload::PayloadStore;
use uuid::Uuid;

use crate::{
    auth::{Principal, Scope},
    db,
    error::{ApiError, ApiResult},
};

#[derive(Debug, Deserialize)]
pub struct NewCassette {
    pub name: String,
}

#[derive(Debug, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Cassette {
    pub id: Uuid,
    pub workflow_slug: String,
    pub name: String,
    pub source_run: Uuid,
    pub def_hash: String,
    pub body_hash: String,
    pub entries: i32,
    pub created_by: String,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

/// `POST /v1/runs/{id}/cassette` — record this run as a reusable fixture.
pub async fn create(
    State(pool): State<PgPool>,
    State(store): State<Arc<PayloadStore>>,
    auth: Principal,
    Path(run_id): Path<Uuid>,
    Json(input): Json<NewCassette>,
) -> ApiResult<(StatusCode, Json<Cassette>)> {
    auth.require(Scope::Write)?;
    let org_id = auth.org_id();

    if input.name.trim().is_empty() {
        return Err(ApiError::BadRequest("a cassette needs a name".into()));
    }

    let mut tx = db::tenant_tx(&pool, &org_id.to_string()).await?;

    let run: Option<(String, String)> =
        sqlx::query_as("SELECT workflow_slug, def_hash FROM runs WHERE id = $1")
            .bind(run_id)
            .fetch_optional(&mut *tx)
            .await?;
    let Some((workflow, def_hash)) = run else {
        return Err(ApiError::NotFound);
    };

    /* The definition the run executed, so the request is hashed over each
    node's *raw* config — the `{{secrets.x}}` templates, not the resolved
    values. The engine consults the cassette before it materialises secrets, so
    hashing the resolved config here would never match at replay. */
    let content: Value =
        sqlx::query_scalar("SELECT content FROM definitions WHERE org_id = $1 AND def_hash = $2")
            .bind(org_id)
            .bind(&def_hash)
            .fetch_one(&mut *tx)
            .await?;
    let definition: trazium_core::def::Definition = serde_json::from_value(content)
        .map_err(|e| ApiError::Server(format!("stored definition unreadable: {e}")))?;
    let raw_config: BTreeMap<String, _> = definition
        .nodes
        .iter()
        .map(|n| (n.id.clone(), n.clone()))
        .collect();

    /* Walk the whole chain. A cassette is a function of the run, so it reads
    every event once rather than sampling. Paged like the export, so a long run
    is a handful of queries and no single spike. */
    let mut pending: BTreeMap<String, Value> = BTreeMap::new();
    let mut entries: Vec<Value> = Vec::new();
    let mut trigger_input = Value::Null;
    let mut after = 0i64;

    loop {
        let page = trazium_runtime::events::fetch(&mut tx, run_id, after, 500).await?;
        if page.is_empty() {
            break;
        }
        after = page.last().map(|e| e.seq).unwrap_or(after);

        for event in &page {
            let payload = payload_of(&store, event).await;
            match event.event_type.as_str() {
                "run.started" => {
                    trigger_input = payload.get("input").cloned().unwrap_or(Value::Null);
                }
                "step.started" => {
                    if let Some(node) = &event.node {
                        pending.insert(node.clone(), payload);
                    }
                }
                "step.completed" => {
                    let Some(node) = &event.node else { continue };
                    let Some(started) = pending.remove(node) else {
                        continue;
                    };
                    /* The request is hashed over the definition's raw node —
                    the same node the engine consults before materialise — and
                    the input the step was given. A node not in the definition
                    (it cannot happen for a run that executed it, but be
                    defensive) is simply not recorded. */
                    let Some(def_node) = raw_config.get(node) else {
                        continue;
                    };
                    let node_input = started.get("input").cloned().unwrap_or(Value::Null);
                    let req = trazium_runtime::cassette::Cassette::request(def_node, &node_input);
                    entries.push(json!({
                        "node": node,
                        "req": req,
                        "output": payload.get("output").cloned().unwrap_or(Value::Null),
                    }));
                }
                _ => {}
            }
        }
    }

    if entries.is_empty() {
        return Err(ApiError::BadRequest(
            "this run recorded no steps to replay — a cassette of nothing would \
             pass every test by testing nothing"
                .into(),
        ));
    }

    let body = json!({
        "workflow": workflow,
        "defHash": def_hash,
        "triggerInput": trigger_input,
        "entries": entries,
    });
    let bytes = trazium_core::canon::canonicalise(&body)
        .map_err(|e| ApiError::Server(e.to_string()))?
        .into_bytes();
    let body_hash = store
        .put(&bytes)
        .await
        .map_err(|e| ApiError::Server(e.to_string()))?;

    let cassette: Cassette = sqlx::query_as(
        "INSERT INTO cassettes
           (org_id, workflow_slug, name, source_run, def_hash, body_hash, entries, created_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
         RETURNING id, workflow_slug, name, source_run, def_hash, body_hash, entries,
                   created_by, created_at",
    )
    .bind(org_id)
    .bind(&workflow)
    .bind(input.name.trim())
    .bind(run_id)
    .bind(&def_hash)
    .bind(&body_hash)
    .bind(entries.len() as i32)
    .bind(auth.actor())
    .fetch_one(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(cassette)))
}

#[derive(Debug, Deserialize)]
pub struct Filter {
    pub workflow: Option<String>,
}

/// `GET /v1/cassettes` — the recordings, newest first, optionally by workflow.
pub async fn list(
    State(pool): State<PgPool>,
    auth: Principal,
    Query(filter): Query<Filter>,
) -> ApiResult<Json<Vec<Cassette>>> {
    auth.require(Scope::Read)?;
    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;
    let all: Vec<Cassette> = sqlx::query_as(
        "SELECT id, workflow_slug, name, source_run, def_hash, body_hash, entries,
                created_by, created_at
           FROM cassettes
          WHERE ($1::text IS NULL OR workflow_slug = $1)
          ORDER BY created_at DESC LIMIT 200",
    )
    .bind(filter.workflow.as_deref())
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(all))
}

/// What a cassette-mode run needs before it starts: where its body is, what to
/// do on drift, and the input it was recorded with.
///
/// Read once at run creation so the run row carries everything the worker needs
/// — the engine loads the body by hash and does not touch this table.
pub async fn for_run(
    tx: &mut sqlx::PgConnection,
    store: &PayloadStore,
    cassette_id: Uuid,
) -> ApiResult<(String, Value)> {
    let body_hash: Option<String> =
        sqlx::query_scalar("SELECT body_hash FROM cassettes WHERE id = $1")
            .bind(cassette_id)
            .fetch_optional(&mut *tx)
            .await?;
    let Some(body_hash) = body_hash else {
        return Err(ApiError::BadRequest("no such cassette".into()));
    };

    let bytes = store
        .get(&body_hash)
        .await
        .map_err(|e| ApiError::Server(format!("the cassette body is gone: {e}")))?;
    let body: Value =
        serde_json::from_slice(&bytes).map_err(|e| ApiError::Server(e.to_string()))?;
    let trigger = body.get("triggerInput").cloned().unwrap_or(Value::Null);

    Ok((body_hash, trigger))
}

/// A payload, whether it rode with the event or spilled to the store.
async fn payload_of(store: &PayloadStore, event: &trazium_runtime::events::StoredEvent) -> Value {
    if let Some(payload) = &event.payload {
        return payload.clone();
    }
    match store.get(&event.payload_hash).await {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        Err(_) => Value::Null,
    }
}
