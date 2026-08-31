//! Binding a policy to a workflow, and reading the binding back.
//!
//! A policy is pushed like any definition (`POST /v1/definitions` sees its
//! `kind: policy` and stores it as one). What lives here is the *binding*: the
//! ref that says which policy a workflow runs under in an environment. It is a
//! ref of its own, separate from the one that points at the workflow's version,
//! so tightening a budget is a change to the policy binding and not a new
//! version of the workflow — which is the whole point of F-110.
//!
//! The pointer is a row; the record of who moved it is a `policy.updated` event
//! in the organisation's control chain, verifiable by the same `verify` as a
//! promotion.

use std::sync::Arc;

use axum::{
    Json,
    extract::{Path, State},
};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use trazium_core::payload::PayloadStore;
use trazium_runtime::events::{NewEvent, append};
use uuid::Uuid;

use crate::{
    auth::{Principal, Scope},
    db,
    error::{ApiError, ApiResult},
    refs::control_run,
};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Binding {
    pub policy_hash: String,
}

#[derive(Debug, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct PolicyRef {
    pub workflow_slug: String,
    pub env_slug: String,
    pub policy_hash: String,
    pub name: String,
    pub previous_hash: Option<String>,
    pub updated_by: String,
    pub updated_at: chrono::DateTime<chrono::Utc>,
}

/// `GET /v1/workflows/{slug}/policies` — which policy is active in each env.
pub async fn for_workflow(
    State(pool): State<PgPool>,
    auth: Principal,
    Path(slug): Path<String>,
) -> ApiResult<Json<Vec<PolicyRef>>> {
    auth.require(Scope::Read)?;
    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;
    let refs: Vec<PolicyRef> = sqlx::query_as(
        "SELECT p.workflow_slug, p.env_slug, p.policy_hash,
                d.content ->> 'name' AS name,
                p.previous_hash, p.updated_by, p.updated_at
           FROM policy_refs p
           JOIN definitions d ON d.org_id = p.org_id AND d.def_hash = p.policy_hash
          WHERE p.workflow_slug = $1
          ORDER BY p.env_slug",
    )
    .bind(&slug)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(refs))
}

/// `PUT /v1/workflows/{slug}/policies/{env}` — bind a policy, or change it.
///
/// The same shape as promoting a version, because it is the same act: move a
/// pointer, and record who moved it. Changing the policy here touches nothing
/// about the workflow's own version — future runs pick up the new policy, the
/// definition is untouched.
pub async fn bind(
    State(pool): State<PgPool>,
    State(store): State<Arc<PayloadStore>>,
    auth: Principal,
    Path((slug, env)): Path<(String, String)>,
    Json(input): Json<Binding>,
) -> ApiResult<Json<PolicyRef>> {
    auth.require(Scope::Deploy)?;
    let org_id = auth.org_id();
    let actor = auth.actor();

    let mut tx = db::tenant_tx(&pool, &org_id.to_string()).await?;

    // The hash names a definition, and that definition is a policy — a workflow
    // hash bound as a policy would fail at the first run, so it is refused here.
    let kind: Option<String> =
        sqlx::query_scalar("SELECT kind::text FROM definitions WHERE def_hash = $1")
            .bind(&input.policy_hash)
            .fetch_optional(&mut *tx)
            .await?;
    match kind.as_deref() {
        Some("policy") => {}
        Some(other) => {
            return Err(ApiError::BadRequest(format!(
                "`{}` is a {other}, not a policy",
                input.policy_hash
            )));
        }
        None => {
            return Err(ApiError::BadRequest(format!(
                "no definition {} — push the policy before binding it",
                input.policy_hash
            )));
        }
    }

    let env_exists: i64 = sqlx::query_scalar("SELECT count(*) FROM environments WHERE slug = $1")
        .bind(&env)
        .fetch_one(&mut *tx)
        .await?;
    if env_exists == 0 {
        return Err(ApiError::BadRequest(format!("no environment `{env}`")));
    }

    let previous: Option<String> = sqlx::query_scalar(
        "SELECT policy_hash FROM policy_refs WHERE workflow_slug = $1 AND env_slug = $2",
    )
    .bind(&slug)
    .bind(&env)
    .fetch_optional(&mut *tx)
    .await?;

    sqlx::query(
        "INSERT INTO policy_refs (org_id, workflow_slug, env_slug, policy_hash, previous_hash, updated_by)
         VALUES ($1, $2, $3, $4, $5, $6)
         ON CONFLICT (org_id, workflow_slug, env_slug) DO UPDATE
           SET policy_hash = EXCLUDED.policy_hash,
               previous_hash = policy_refs.policy_hash,
               updated_by = EXCLUDED.updated_by,
               updated_at = now()",
    )
    .bind(org_id)
    .bind(&slug)
    .bind(&env)
    .bind(&input.policy_hash)
    .bind(&previous)
    .bind(&actor)
    .execute(&mut *tx)
    .await?;

    append(
        &mut tx,
        &store,
        org_id,
        NewEvent {
            run_id: control_run(org_id),
            event_type: "policy.updated".into(),
            actor,
            node: Some(format!("{slug}@{env}")),
            payload: serde_json::json!({
                "workflow": slug,
                "env": env,
                "from": previous,
                "to": input.policy_hash,
            }),
        },
    )
    .await?;

    let row: PolicyRef = sqlx::query_as(
        "SELECT p.workflow_slug, p.env_slug, p.policy_hash,
                d.content ->> 'name' AS name,
                p.previous_hash, p.updated_by, p.updated_at
           FROM policy_refs p
           JOIN definitions d ON d.org_id = p.org_id AND d.def_hash = p.policy_hash
          WHERE p.workflow_slug = $1 AND p.env_slug = $2",
    )
    .bind(&slug)
    .bind(&env)
    .fetch_one(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(Json(row))
}

#[derive(Debug, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Violation {
    pub run_id: Uuid,
    pub node: Option<String>,
    pub rule: String,
    pub detail: String,
    pub at: chrono::DateTime<chrono::Utc>,
}

/// `GET /v1/workflows/{slug}/policies/violations` — the recent ones.
///
/// A policy tab reads this to show what the policy has been catching, so a
/// tightened budget or a new deny pattern is visible as it does its job rather
/// than only in the timeline of one run somebody happened to open.
pub async fn violations(
    State(pool): State<PgPool>,
    auth: Principal,
    Path(slug): Path<String>,
) -> ApiResult<Json<Vec<Violation>>> {
    auth.require(Scope::Read)?;
    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;
    let rows: Vec<Violation> = sqlx::query_as(
        "SELECT e.run_id,
                e.node,
                e.payload ->> 'rule'   AS rule,
                e.payload ->> 'detail' AS detail,
                e.created_at AS at
           FROM events e
           JOIN runs r ON r.id = e.run_id
          WHERE r.workflow_slug = $1 AND e.event_type = 'policy.violation'
          ORDER BY e.created_at DESC
          LIMIT 50",
    )
    .bind(&slug)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(rows))
}

/// The policy bound to this workflow in this environment, if any.
///
/// Resolved at run creation and pinned to the run, exactly as the definition
/// is: a policy promoted a minute later does not change what a run already
/// under way was governed by.
pub async fn active_for(
    tx: &mut sqlx::PgConnection,
    workflow: &str,
    env: &str,
) -> ApiResult<Option<String>> {
    let hash: Option<String> = sqlx::query_scalar(
        "SELECT policy_hash FROM policy_refs WHERE workflow_slug = $1 AND env_slug = $2",
    )
    .bind(workflow)
    .bind(env)
    .fetch_optional(&mut *tx)
    .await?;
    Ok(hash)
}
