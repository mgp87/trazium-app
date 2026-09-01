//! `/v1/definitions` — where a version comes from.
//!
//! A definition IS its hash, so the write is idempotent by construction:
//! pushing the same content twice is one row and one version, whether it
//! arrived from the editor, from `trazium push`, or from a `curl` in someone's
//! pipeline. Nothing here can overwrite a definition — the app role holds no
//! UPDATE or DELETE on the table (0007) — so a hash, once published, means one
//! thing forever.
//!
//! YAML and JSON both arrive here, because JSON is YAML and one parser is one
//! set of rules. A file that will not parse comes back with the line.

use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode, header},
    response::IntoResponse,
};
use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::{PgPool, Row};
use trazium_core::def::{DefError, Definition};

use crate::{
    auth::{Principal, Scope},
    db,
    error::{ApiError, ApiResult},
};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredDefinition {
    pub def_hash: String,
    pub kind: String,
    pub name: String,
    pub created_by: String,
    pub created_at: DateTime<Utc>,
    /// The definition itself, as canonical JSON.
    pub content: serde_json::Value,
}

/// Whether this document is a policy rather than a workflow.
///
/// Read from the `kind` field without a full parse — the parsers disagree on
/// everything else, so which one to use has to be decided first. A cheap peek
/// at the one line that says so.
fn is_policy(body: &str) -> bool {
    body.lines().any(|line| {
        let line = line.trim();
        line == "kind: policy" || line == "kind: 'policy'" || line == "kind: \"policy\""
    })
}

impl From<DefError> for ApiError {
    fn from(e: DefError) -> Self {
        // Every one of these is something the caller can fix in their file.
        ApiError::BadRequest(e.to_string())
    }
}

/// `POST /v1/definitions`
///
/// Body is the YAML (or JSON) a customer wrote. `201` when this content is new,
/// `200` when it was already here — the second push of an unchanged file is not
/// an error, it is the normal state of a pipeline that runs on every commit.
pub async fn create(
    State(pool): State<PgPool>,
    auth: Principal,
    headers: HeaderMap,
    body: String,
) -> ApiResult<impl IntoResponse> {
    auth.require(Scope::Write)?;

    if body.trim().is_empty() {
        return Err(ApiError::BadRequest("the body is empty".into()));
    }
    /* The content type is not consulted. YAML is a superset of JSON, the
    parser takes both, and a customer whose CI sets the wrong header should
    get their definition stored rather than a lecture. */
    let _ = headers.get(header::CONTENT_TYPE);

    /* A document declares its own kind. A policy has `kind: policy` at the top
    and a shape of its own — budgets and patterns, not nodes and edges — so it
    goes down a different parser and is stored as a policy. Everything else is
    a workflow, which is the overwhelming default and needs no `kind`. */
    let (kind, def_hash, content): (&str, String, serde_json::Value) = if is_policy(&body) {
        let policy = trazium_core::policy::Policy::parse(&body)
            .map_err(|e| ApiError::BadRequest(e.to_string()))?;
        let content = serde_json::from_str(
            &policy
                .canonical()
                .map_err(|e| ApiError::BadRequest(e.to_string()))?,
        )
        .expect("canonical JSON parses");
        (
            "policy",
            policy
                .hash()
                .map_err(|e| ApiError::BadRequest(e.to_string()))?,
            content,
        )
    } else {
        let def = Definition::parse(&body)?;
        let content = serde_json::from_str(&def.canonical()?).expect("canonical JSON parses");
        ("workflow", def.hash()?, content)
    };

    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;
    let inserted = sqlx::query(
        "INSERT INTO definitions (org_id, def_hash, kind, content, created_by)
         VALUES ($1, $2, $3::def_kind, $4, $5)
         ON CONFLICT (org_id, def_hash) DO NOTHING",
    )
    .bind(auth.org_id())
    .bind(&def_hash)
    .bind(kind)
    .bind(&content)
    .bind(auth.actor())
    .execute(&mut *tx)
    .await?
    .rows_affected()
        == 1;

    /* The push is what creates the workflow. A definition names the workflow it
    is a version of, so a container that only appeared after a separate call
    would be a step every pipeline forgets exactly once — and the symptom is a
    version nobody can promote. Policies have no container of their own: they
    are bound to a workflow rather than being versions of one. */
    if kind == "workflow"
        && let Some(name) = content.get("name").and_then(|n| n.as_str())
        && let Some(slug) = crate::workflows::slugify(name)
    {
        crate::workflows::upsert(
            &mut tx,
            auth.org_id(),
            &slug,
            name,
            crate::workflows::trigger_of(&content),
            &auth.actor(),
        )
        .await?;
    }

    let stored = load(&mut tx, &def_hash).await?.expect("just written");
    tx.commit().await?;

    let status = if inserted {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok((status, Json(stored)))
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DefinitionSummary {
    pub def_hash: String,
    pub kind: String,
    pub name: String,
    pub created_by: String,
    pub created_at: DateTime<Utc>,
    /// How many nodes this version has. Cheap here, and the alternative is
    /// every caller downloading a workflow body to count them.
    pub node_count: i64,
    /// The environments whose pointer is on this exact hash — the difference
    /// between a version list and a deployment history.
    pub refs: Vec<String>,
}

/// `GET /v1/definitions` — the organisation's versions, newest first.
///
/// Without the content: a version list is a list of hashes and who pushed
/// them, and a page of it should not carry a megabyte of workflow bodies.
pub async fn list(
    State(pool): State<PgPool>,
    auth: Principal,
) -> ApiResult<Json<Vec<DefinitionSummary>>> {
    auth.require(Scope::Read)?;

    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;
    let rows = sqlx::query(
        "SELECT d.def_hash, d.kind::text AS kind, d.content ->> 'name' AS name,
                d.created_by, d.created_at,
                coalesce(jsonb_array_length(d.content -> 'nodes'), 0) AS node_count,
                coalesce(
                  (SELECT array_agg(r.env_slug ORDER BY r.env_slug)
                     FROM refs r WHERE r.def_hash = d.def_hash),
                  ARRAY[]::text[]
                ) AS refs
         FROM definitions d
         ORDER BY d.created_at DESC, d.def_hash
         LIMIT 200",
    )
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;

    Ok(Json(
        rows.into_iter()
            .map(|r| DefinitionSummary {
                def_hash: r.get("def_hash"),
                kind: r.get("kind"),
                name: r.get::<Option<String>, _>("name").unwrap_or_default(),
                created_by: r.get("created_by"),
                created_at: r.get("created_at"),
                node_count: r.get::<i32, _>("node_count") as i64,
                refs: r.get("refs"),
            })
            .collect(),
    ))
}

/// `GET /v1/definitions/{hash}`
pub async fn get(
    State(pool): State<PgPool>,
    auth: Principal,
    Path(def_hash): Path<String>,
) -> ApiResult<Json<StoredDefinition>> {
    auth.require(Scope::Read)?;

    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;
    let found = load(&mut tx, &def_hash).await?;
    tx.commit().await?;

    found.map(Json).ok_or(ApiError::NotFound)
}

async fn load(tx: &mut sqlx::PgConnection, def_hash: &str) -> ApiResult<Option<StoredDefinition>> {
    let row = sqlx::query(
        "SELECT def_hash, kind::text AS kind, content, created_by, created_at
         FROM definitions WHERE def_hash = $1",
    )
    .bind(def_hash)
    .fetch_optional(&mut *tx)
    .await?;

    Ok(row.map(|r| {
        let content: serde_json::Value = r.get("content");
        StoredDefinition {
            def_hash: r.get("def_hash"),
            kind: r.get("kind"),
            name: content
                .get("name")
                .and_then(|n| n.as_str())
                .unwrap_or_default()
                .to_string(),
            created_by: r.get("created_by"),
            created_at: r.get("created_at"),
            content,
        }
    }))
}

/// `GET /v1/schema/workflow-v1.json` — the schema the server validates against,
/// served by the server that validates against it.
///
/// Public: a YAML language server fetching it has no token, and there is
/// nothing here that is not already published on trazium.dev.
pub async fn schema() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "application/schema+json")],
        Json(trazium_core::def::json_schema()),
    )
}
