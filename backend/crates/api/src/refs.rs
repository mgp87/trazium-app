//! Refs — "production" is a pointer, and deploying is moving it.
//!
//! Nothing is copied, promoted or rebuilt: a definition is immutable and already
//! stored, so a promotion writes one row and one event. Rollback is the same
//! operation pointed backwards, which is why it is boring and why it is
//! recorded exactly like the deploy it undoes.
//!
//! The event goes into the chain, on the organisation's control-plane run —
//! a deterministic run id derived from the org, so who moved production and
//! when is append-only, hash-linked and verifiable by the same `verify` a
//! customer runs on any other run. Control-plane actions have no execution to
//! belong to; giving them a chain of their own is what makes the promotion
//! history evidence rather than a table someone could edit. F-133 widens this
//! to every control-plane action.

use std::sync::Arc;

use trazium_runtime::events::{NewEvent, append};

use crate::{
    auth::{Principal, Scope},
    db,
    error::{ApiError, ApiResult},
};
use axum::{
    Json,
    extract::{Path, State},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, Row};

pub use trazium_core::event::control_run;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Ref {
    pub workflow: String,
    pub env: String,
    /// Null when nothing has ever been promoted here.
    pub hash: Option<String>,
    pub previous_hash: Option<String>,
    pub updated_by: Option<String>,
    pub updated_at: Option<DateTime<Utc>>,
}

const COLUMNS: &str = "workflow_slug, env_slug, def_hash, previous_hash, updated_by, updated_at";

fn row_to_ref(r: &sqlx::postgres::PgRow) -> Ref {
    Ref {
        workflow: r.get("workflow_slug"),
        env: r.get("env_slug"),
        hash: r.get("def_hash"),
        previous_hash: r.get("previous_hash"),
        updated_by: r.get("updated_by"),
        updated_at: r.get("updated_at"),
    }
}

/// `GET /v1/refs` — every pointer in the organisation. What is live, everywhere.
pub async fn list(State(pool): State<PgPool>, auth: Principal) -> ApiResult<Json<Vec<Ref>>> {
    auth.require(Scope::Read)?;

    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;
    let rows = sqlx::query(&format!(
        "SELECT {COLUMNS} FROM refs ORDER BY workflow_slug, env_slug"
    ))
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;

    Ok(Json(rows.iter().map(row_to_ref).collect()))
}

/// `GET /v1/workflows/{slug}/refs` — every stage of the pipeline, including the
/// ones holding nothing.
///
/// The empty stages matter: "staging has never had this workflow" is the
/// answer a promotion screen needs, and an absent row would render as an absent
/// environment instead.
pub async fn for_workflow(
    State(pool): State<PgPool>,
    auth: Principal,
    Path(slug): Path<String>,
) -> ApiResult<Json<Vec<Ref>>> {
    auth.require(Scope::Read)?;

    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;

    let known: i64 = sqlx::query_scalar("SELECT count(*) FROM workflows WHERE slug = $1")
        .bind(&slug)
        .fetch_one(&mut *tx)
        .await?;
    if known == 0 {
        return Err(ApiError::NotFound);
    }

    let rows = sqlx::query(
        "SELECT e.slug AS env_slug, $1::text AS workflow_slug,
                r.def_hash, r.previous_hash, r.updated_by, r.updated_at
         FROM environments e
         LEFT JOIN refs r ON r.env_slug = e.slug AND r.workflow_slug = $1
         WHERE e.kind <> 'draft'
         ORDER BY e.rank",
    )
    .bind(&slug)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;

    Ok(Json(rows.iter().map(row_to_ref).collect()))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Promotion {
    pub def_hash: String,
}

/// `PUT /v1/workflows/{slug}/refs/{env}` — point an environment at a version.
///
/// Scoped `deploy`: this is the one call that changes what runs in production,
/// and it is deliberately not `write`, so a token that can push definitions
/// cannot also decide which of them is live.
pub async fn promote(
    State(pool): State<PgPool>,
    State(store): State<Arc<trazium_core::payload::PayloadStore>>,
    auth: Principal,
    Path((slug, env)): Path<(String, String)>,
    Json(input): Json<Promotion>,
) -> ApiResult<Json<Ref>> {
    auth.require(Scope::Deploy)?;

    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;

    /* Each of these is a different sentence to read at 3am, so they are three
    checks rather than one foreign key violation. */
    let workflow: i64 = sqlx::query_scalar("SELECT count(*) FROM workflows WHERE slug = $1")
        .bind(&slug)
        .fetch_one(&mut *tx)
        .await?;
    if workflow == 0 {
        return Err(ApiError::NotFound);
    }

    let target: Option<String> =
        sqlx::query_scalar("SELECT kind::text FROM environments WHERE slug = $1")
            .bind(&env)
            .fetch_optional(&mut *tx)
            .await?;
    let Some(kind) = target else {
        return Err(ApiError::BadRequest(format!(
            "this organisation has no environment `{env}`"
        )));
    };
    if kind == "draft" {
        return Err(ApiError::BadRequest(
            "draft is where a workflow is written, not somewhere to promote into".into(),
        ));
    }

    let known: i64 = sqlx::query_scalar("SELECT count(*) FROM definitions WHERE def_hash = $1")
        .bind(&input.def_hash)
        .fetch_one(&mut *tx)
        .await?;
    if known == 0 {
        return Err(ApiError::BadRequest(format!(
            "no definition {} — push it before promoting it",
            input.def_hash
        )));
    }

    /* A definition that names a secret this environment does not have would
    fail three hours into a run. Refused here instead, while somebody is
    looking at the screen that promoted it. */
    let content: serde_json::Value =
        sqlx::query_scalar("SELECT content FROM definitions WHERE def_hash = $1")
            .bind(&input.def_hash)
            .fetch_one(&mut *tx)
            .await?;
    if let Ok(def) = serde_json::from_value::<trazium_core::def::Definition>(content) {
        let wanted = trazium_runtime::secrets::referenced(&def);
        let missing = trazium_runtime::secrets::missing(&mut tx, &env, &wanted)
            .await
            .map_err(|e| ApiError::BadRequest(e.to_string()))?;
        if !missing.is_empty() {
            return Err(ApiError::BadRequest(format!(
                "`{env}` has no secret {} — set {} before promoting",
                missing
                    .iter()
                    .map(|n| format!("`{n}`"))
                    .collect::<Vec<_>>()
                    .join(", "),
                if missing.len() == 1 { "it" } else { "them" }
            )));
        }
    }

    let previous: Option<String> =
        sqlx::query_scalar("SELECT def_hash FROM refs WHERE workflow_slug = $1 AND env_slug = $2")
            .bind(&slug)
            .bind(&env)
            .fetch_optional(&mut *tx)
            .await?;

    /* Promoting what is already there is not an error and not a second event:
    a pipeline that redeploys an unchanged commit should be quiet. */
    if previous.as_deref() == Some(input.def_hash.as_str()) {
        let row = sqlx::query(&format!(
            "SELECT {COLUMNS} FROM refs WHERE workflow_slug = $1 AND env_slug = $2"
        ))
        .bind(&slug)
        .bind(&env)
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        return Ok(Json(row_to_ref(&row)));
    }

    let actor = auth.actor();
    let row = sqlx::query(&format!(
        "INSERT INTO refs (org_id, workflow_slug, env_slug, def_hash, previous_hash, updated_by)
         VALUES ($1, $2, $3, $4, $5, $6)
         ON CONFLICT (org_id, workflow_slug, env_slug) DO UPDATE
           SET def_hash = EXCLUDED.def_hash,
               previous_hash = refs.def_hash,
               updated_by = EXCLUDED.updated_by,
               updated_at = now()
         RETURNING {COLUMNS}"
    ))
    .bind(auth.org_id())
    .bind(&slug)
    .bind(&env)
    .bind(&input.def_hash)
    .bind(&previous)
    .bind(&actor)
    .fetch_one(&mut *tx)
    .await?;

    /* The pointer and the record of moving it land in one transaction. A
    promotion nobody can prove happened is the failure this product exists to
    prevent. */
    append(
        &mut tx,
        &store,
        auth.org_id(),
        NewEvent {
            run_id: control_run(auth.org_id()),
            event_type: "ref.updated".into(),
            actor,
            node: Some(format!("{slug}@{env}")),
            payload: serde_json::json!({
                "workflow": slug,
                "env": env,
                "from": previous,
                "to": input.def_hash,
            }),
        },
    )
    .await?;

    tx.commit().await?;
    Ok(Json(row_to_ref(&row)))
}

/// `GET /v1/environments` — the organisation's pipeline, in promotion order.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvironmentDef {
    pub slug: String,
    pub name: String,
    pub rank: i32,
    pub kind: String,
    pub mandatory: bool,
    pub description: String,
}

pub async fn environments(
    State(pool): State<PgPool>,
    auth: Principal,
) -> ApiResult<Json<Vec<EnvironmentDef>>> {
    auth.require(Scope::Read)?;

    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;
    let rows = sqlx::query(
        "SELECT slug, name, rank, kind::text AS kind, mandatory, description
         FROM environments ORDER BY rank",
    )
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;

    Ok(Json(
        rows.into_iter()
            .map(|r| EnvironmentDef {
                slug: r.get("slug"),
                name: r.get("name"),
                rank: r.get("rank"),
                kind: r.get("kind"),
                mandatory: r.get("mandatory"),
                description: r.get("description"),
            })
            .collect(),
    ))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewEnvironment {
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// `standard` or `protected`. There is exactly one `draft` and it is
    /// seeded, so nothing may declare itself another.
    pub kind: String,
    /// The rank this one goes after. The pipeline is an order, so a new stage
    /// is described by where it sits rather than by a number to invent.
    pub after_rank: i32,
}

/// `POST /v1/environments` — a new stage in the customer's own pipeline.
///
/// Ranks are an order, not an index: everything after the insertion point
/// shifts up, and the result is renumbered from zero so no gaps or halves
/// survive the call. The shift is done in two passes because the uniqueness of
/// `(org_id, rank)` is checked row by row — incrementing in place would collide
/// with the row it is about to move.
pub async fn create_environment(
    State(pool): State<PgPool>,
    auth: Principal,
    Json(input): Json<NewEnvironment>,
) -> ApiResult<(axum::http::StatusCode, Json<EnvironmentDef>)> {
    auth.require(Scope::Admin)?;

    let name = input.name.trim();
    let slug = crate::workflows::slugify(name)
        .ok_or_else(|| ApiError::BadRequest("a name needs at least one letter or digit".into()))?;
    if !matches!(input.kind.as_str(), "standard" | "protected") {
        return Err(ApiError::BadRequest(format!(
            "`{}` is not an environment kind — use standard or protected",
            input.kind
        )));
    }

    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;

    let taken: i64 = sqlx::query_scalar("SELECT count(*) FROM environments WHERE slug = $1")
        .bind(&slug)
        .fetch_one(&mut *tx)
        .await?;
    if taken > 0 {
        return Err(ApiError::Conflict(format!("{slug} already exists")));
    }

    /* Everything is moved far out of the way first, then brought back down.
    `(org_id, rank)` is unique and Postgres checks it row by row, so a
    renumbering that reused a value some row had not vacated yet would trip the
    index halfway through the statement — the classic way this operation
    fails, and only under whichever plan the query happens to pick.

    Spreading by a factor rather than by an offset leaves a slot between every
    pair of stages, which is where the new one goes. The final pass brings the
    whole pipeline back to 0..n-1, so the numbers never grow. */
    sqlx::query("UPDATE environments SET rank = rank * 1000 + 1000")
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO environments (org_id, slug, name, rank, kind, mandatory, description)
         VALUES ($1, $2, $3, $4, $5::env_kind, false, $6)",
    )
    .bind(auth.org_id())
    .bind(&slug)
    .bind(name)
    .bind(input.after_rank * 1000 + 1500)
    .bind(&input.kind)
    .bind(input.description.trim())
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "UPDATE environments e
            SET rank = ordered.position
           FROM (SELECT slug, (row_number() OVER (ORDER BY rank) - 1)::int AS position
                   FROM environments) AS ordered
          WHERE e.slug = ordered.slug AND e.rank <> ordered.position",
    )
    .execute(&mut *tx)
    .await?;

    let row = sqlx::query(
        "SELECT slug, name, rank, kind::text AS kind, mandatory, description
           FROM environments WHERE slug = $1",
    )
    .bind(&slug)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;

    Ok((
        axum::http::StatusCode::CREATED,
        Json(EnvironmentDef {
            slug: row.get("slug"),
            name: row.get("name"),
            rank: row.get("rank"),
            kind: row.get("kind"),
            mandatory: row.get("mandatory"),
            description: row.get("description"),
        }),
    ))
}
