//! Human-in-command: the authority is human, and demonstrable.
//!
//! Two controls, answering different questions.
//!
//! A **kill-switch** answers "stop everything, now". It stops the runs that are
//! going, drains the queue behind them, and refuses new ones until somebody
//! deliberately releases it. Scoped, because the blast radius of an incident
//! usually is — one workflow misbehaving is not a reason to stop payroll.
//!
//! A **delegation boundary** answers "there are things nothing decides alone".
//! It is org-wide and a workflow cannot lower it, which is the entire point:
//! the people who write workflows are not the people who get to decide which
//! actions need a person.
//!
//! # Why disarming takes two steps
//!
//! Engaging is one step because an emergency is. Releasing is two, with the
//! second echoing a token the first returned, because a switch that a
//! distracted click can release is a switch nobody trusts enough to engage.
//! The pause between them is the feature.
//!
//! # Why it needs `admin`
//!
//! Stopping an organisation is not a thing a pipeline should be able to do
//! with a deploy key, and neither is releasing one. `write` runs workflows;
//! this ends them.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgPool;
use std::sync::Arc;
use trazium_core::payload::PayloadStore;
use uuid::Uuid;

use crate::{
    auth::{Principal, Scope},
    db,
    error::{ApiError, ApiResult},
};

/// What a switch covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Scoped {
    Org,
    Env,
    Workflow,
}

impl Scoped {
    fn as_str(self) -> &'static str {
        match self {
            Self::Org => "org",
            Self::Env => "env",
            Self::Workflow => "workflow",
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Engage {
    pub scope: Scoped,
    /// The environment or workflow. Absent for an organisation.
    #[serde(default)]
    pub target: Option<String>,
    pub reason: String,
}

#[derive(Debug, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Switch {
    pub id: Uuid,
    pub scope: String,
    pub target: Option<String>,
    pub engaged_at: chrono::DateTime<chrono::Utc>,
    pub engaged_by: String,
    pub reason: String,
    pub disarm_asked_at: Option<chrono::DateTime<chrono::Utc>>,
    pub disarm_asked_by: Option<String>,
    pub disarmed_at: Option<chrono::DateTime<chrono::Utc>>,
    pub disarmed_by: Option<String>,
    pub disarm_reason: Option<String>,
    /// How many runs this stopped when it was engaged.
    #[sqlx(default)]
    pub stopped: i64,
}

const COLUMNS: &str = "id, scope, target, engaged_at, engaged_by, reason,
     disarm_asked_at, disarm_asked_by, disarmed_at, disarmed_by, disarm_reason, 0::bigint AS stopped";

/// `POST /v1/killswitch` — stop, now.
///
/// Three things happen, in this order, and the order matters. New runs are
/// refused first, because a switch that stops what is running while the queue
/// keeps starting more has stopped nothing. Then the queue is drained. Then
/// every run still going is asked to stop, through the same cooperative signal
/// a person pressing pause uses — so a run stops at a checkpoint where it is
/// coherent rather than being torn down mid-step.
pub async fn engage(
    State(pool): State<PgPool>,
    State(store): State<Arc<PayloadStore>>,
    auth: Principal,
    Json(input): Json<Engage>,
) -> ApiResult<(StatusCode, Json<Switch>)> {
    auth.require(Scope::Admin)?;
    let org_id = auth.org_id();
    let actor = auth.actor();

    if input.reason.trim().is_empty() {
        return Err(ApiError::BadRequest(
            "engaging a kill-switch needs a reason: it is the first thing anybody \
             asks afterwards, and the person pressing it is the one who knows"
                .into(),
        ));
    }
    let target = match (input.scope, input.target.as_deref()) {
        (Scoped::Org, _) => None,
        (_, Some(t)) if !t.trim().is_empty() => Some(t.trim().to_string()),
        (scope, _) => {
            return Err(ApiError::BadRequest(format!(
                "a `{}` kill-switch needs a target — which one",
                scope.as_str()
            )));
        }
    };

    let mut tx = db::tenant_tx(&pool, &org_id.to_string()).await?;

    /* The row goes in first. Everything below reads it — the run creation path
    and the worker's claim both ask whether a switch is live — so writing it
    last would leave a window where the queue is drained and refilling. */
    let switch: Switch = sqlx::query_as(&format!(
        "INSERT INTO kill_switches (org_id, scope, target, engaged_by, reason)
         VALUES ($1, $2, $3, $4, $5)
         RETURNING {COLUMNS}"
    ))
    .bind(org_id)
    .bind(input.scope.as_str())
    .bind(&target)
    .bind(&actor)
    .bind(input.reason.trim())
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| match e {
        sqlx::Error::Database(db) if db.is_unique_violation() => ApiError::BadRequest(
            "this is already stopped — engaging twice is not a second incident, \
             and would leave a switch behind when the first is released"
                .into(),
        ),
        other => other.into(),
    })?;

    /* Which runs this covers. An org switch covers everything unfinished; the
    others narrow by the column the run recorded, not by the pointer it
    followed. */
    let covered: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM runs
          WHERE state IN ('pending', 'running', 'waiting_approval', 'paused')
            AND ($1 = 'org'
              OR ($1 = 'env'      AND env_slug = $2)
              OR ($1 = 'workflow' AND workflow_slug = $2))",
    )
    .bind(input.scope.as_str())
    .bind(&target)
    .fetch_all(&mut *tx)
    .await?;

    /* Drained, so nothing is handed out between now and the moment each run
    notices. The worker also refuses a claim whose run is stopped — belt and
    braces, because a run already claimed is not in this table. */
    sqlx::query("DELETE FROM run_queue WHERE run_id = ANY($1)")
        .bind(&covered)
        .execute(&mut *tx)
        .await?;

    for run in &covered {
        /* The same cooperative signal a person uses. A run that is executing
        stops at its next checkpoint and writes its own ending; one that never
        started is ended here, because there is no engine to notice. */
        trazium_runtime::events::append(
            &mut tx,
            &store,
            org_id,
            trazium_runtime::events::NewEvent {
                run_id: *run,
                event_type: "run.cancel_requested".into(),
                actor: actor.clone(),
                node: None,
                payload: json!({
                    "reason": format!("kill-switch: {}", input.reason.trim()),
                    "killSwitch": switch.id,
                }),
            },
        )
        .await?;
    }

    sqlx::query(
        "UPDATE runs SET state = 'cancelled', ended_at = now()
          WHERE id = ANY($1) AND state IN ('pending', 'paused')",
    )
    .bind(&covered)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;

    Ok((
        StatusCode::CREATED,
        Json(Switch {
            stopped: covered.len() as i64,
            ..switch
        }),
    ))
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Disarm {
    /// Echoed from the first step. Its absence *is* the first step.
    #[serde(default)]
    pub token: Option<String>,
    #[serde(default)]
    pub reason: String,
}

/// What the second step has to echo, and what it is about to release.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Challenge {
    pub token: String,
    pub scope: String,
    pub target: Option<String>,
    pub reason: String,
    pub engaged_by: String,
    pub engaged_at: chrono::DateTime<chrono::Utc>,
}

/// `POST /v1/killswitch/{id}/disarm` — twice.
///
/// Without a token this proposes and returns one, along with what is about to
/// be released. With the matching token it releases. The gap between the two
/// is the whole mechanism: it makes releasing a thing somebody read before
/// they did.
pub async fn disarm(
    State(pool): State<PgPool>,
    auth: Principal,
    Path(id): Path<Uuid>,
    body: Option<Json<Disarm>>,
) -> ApiResult<Json<serde_json::Value>> {
    auth.require(Scope::Admin)?;
    let org_id = auth.org_id();
    let actor = auth.actor();
    let Json(input) = body.unwrap_or_default();

    let mut tx = db::tenant_tx(&pool, &org_id.to_string()).await?;
    /// A switch as the disarm path needs it: enough to describe what is about
    /// to be released, and nothing more.
    #[derive(sqlx::FromRow)]
    struct Live {
        scope: String,
        target: Option<String>,
        reason: String,
        engaged_by: String,
        engaged_at: chrono::DateTime<chrono::Utc>,
        disarm_token: Option<String>,
    }

    let live: Option<Live> = sqlx::query_as(
        "SELECT scope, target, reason, engaged_by, engaged_at, disarm_token
           FROM kill_switches WHERE id = $1 AND disarmed_at IS NULL",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;

    let Some(Live {
        scope,
        target,
        reason,
        engaged_by,
        engaged_at,
        disarm_token: stored,
    }) = live
    else {
        /* Not found and already released are one answer on purpose. Both mean
        "there is nothing here to release", and telling them apart tells
        somebody who guessed an id that they guessed right. */
        return Err(ApiError::NotFound);
    };

    let Some(token) = input.token else {
        // Step one: propose, and say what is being released.
        let token = Uuid::new_v4().to_string();
        sqlx::query(
            "UPDATE kill_switches
                SET disarm_token = $2, disarm_asked_at = now(), disarm_asked_by = $3
              WHERE id = $1",
        )
        .bind(id)
        .bind(&token)
        .bind(&actor)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;

        return Ok(Json(json!({
            "confirm": Challenge { token, scope, target, reason, engaged_by, engaged_at },
        })));
    };

    /* A token from a different proposal, or none at all. Refused rather than
    accepted, because the point of the two steps is that the second one is
    about the same switch the first one described. */
    if stored.as_deref() != Some(token.as_str()) {
        return Err(ApiError::BadRequest(
            "that is not the confirmation this switch is waiting for — ask again, \
             read what it says, and echo the token it gives you"
                .into(),
        ));
    }
    if input.reason.trim().is_empty() {
        return Err(ApiError::BadRequest(
            "releasing a kill-switch needs a reason: somebody decided the incident \
             is over, and that decision is the record"
                .into(),
        ));
    }

    sqlx::query(
        "UPDATE kill_switches
            SET disarmed_at = now(), disarmed_by = $2, disarm_reason = $3, disarm_token = NULL
          WHERE id = $1",
    )
    .bind(id)
    .bind(&actor)
    .bind(input.reason.trim())
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    /* Nothing is restarted. A run cancelled by a switch stays cancelled — the
    engine is not going to guess which of them somebody still wants, and
    silently resuming a hundred runs is the second incident. */
    Ok(Json(json!({
        "disarmed": true,
        "note": "new runs may start again. Nothing that was stopped is restarted.",
    })))
}

/// `GET /v1/killswitch` — what is stopped, and everything that ever was.
///
/// Both in one answer, because the question behind it is usually "is this
/// happening again" and a history nobody can reach is a history nobody reads.
pub async fn list(State(pool): State<PgPool>, auth: Principal) -> ApiResult<Json<Vec<Switch>>> {
    auth.require(Scope::Read)?;
    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;
    let all: Vec<Switch> = sqlx::query_as(&format!(
        "SELECT {COLUMNS} FROM kill_switches ORDER BY engaged_at DESC LIMIT 200"
    ))
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(all))
}

/// Whether anything stops this workflow, in this environment, from starting.
///
/// Read on the creation path of every run, which is why it is a query against
/// a small indexed table rather than a fold of the log.
pub async fn stopped_by(
    tx: &mut sqlx::PgConnection,
    workflow: &str,
    env: &str,
) -> ApiResult<Option<(String, String)>> {
    let hit: Option<(String, String)> = sqlx::query_as(
        "SELECT scope, reason FROM kill_switches
          WHERE disarmed_at IS NULL
            AND (scope = 'org'
              OR (scope = 'env'      AND target = $2)
              OR (scope = 'workflow' AND target = $1))
          ORDER BY engaged_at ASC LIMIT 1",
    )
    .bind(workflow)
    .bind(env)
    .fetch_optional(&mut *tx)
    .await?;
    Ok(hit)
}

/* ------------------------------------------------------------- boundaries */

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewBoundary {
    /// The node type, or `*` for every type.
    pub node_kind: String,
    /// A regular expression over the node's configuration, or nothing for any.
    #[serde(default)]
    pub matches: Option<String>,
    pub reason: String,
}

#[derive(Debug, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Boundary {
    pub id: Uuid,
    pub node_kind: String,
    pub matches: Option<String>,
    pub reason: String,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub created_by: String,
}

/// `POST /v1/boundaries` — an action nothing takes on its own.
pub async fn add_boundary(
    State(pool): State<PgPool>,
    auth: Principal,
    Json(input): Json<NewBoundary>,
) -> ApiResult<(StatusCode, Json<Boundary>)> {
    auth.require(Scope::Admin)?;

    if input.reason.trim().is_empty() {
        return Err(ApiError::BadRequest(
            "a boundary needs a reason: it is shown to whoever ends up approving, \
             and \"policy\" is not something anybody can act on"
                .into(),
        ));
    }
    /* Compiled here so a pattern that cannot match is refused at the point
    somebody could still fix it. A boundary that silently never fires is worse
    than no boundary, because the organisation believes it has one. */
    if let Some(pattern) = input.matches.as_deref()
        && let Err(e) = regex::Regex::new(pattern)
    {
        return Err(ApiError::BadRequest(format!(
            "`matches` is not a pattern this can use: {e}"
        )));
    }

    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;
    let made: Boundary = sqlx::query_as(
        "INSERT INTO delegation_boundaries (org_id, node_kind, matches, reason, created_by)
         VALUES ($1, $2, $3, $4, $5)
         RETURNING id, node_kind, matches, reason, created_at, created_by",
    )
    .bind(auth.org_id())
    .bind(input.node_kind.trim())
    .bind(input.matches.as_deref())
    .bind(input.reason.trim())
    .bind(auth.actor())
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(made)))
}

/// `GET /v1/boundaries` — what always needs a person.
pub async fn boundaries(
    State(pool): State<PgPool>,
    auth: Principal,
) -> ApiResult<Json<Vec<Boundary>>> {
    auth.require(Scope::Read)?;
    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;
    let all: Vec<Boundary> = sqlx::query_as(
        "SELECT id, node_kind, matches, reason, created_at, created_by
           FROM delegation_boundaries WHERE removed_at IS NULL ORDER BY created_at",
    )
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(all))
}

/// `DELETE /v1/boundaries/{id}` — a decision with a date, not a delete.
pub async fn remove_boundary(
    State(pool): State<PgPool>,
    auth: Principal,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    auth.require(Scope::Admin)?;
    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;
    let hit = sqlx::query(
        "UPDATE delegation_boundaries SET removed_at = now(), removed_by = $2
          WHERE id = $1 AND removed_at IS NULL",
    )
    .bind(id)
    .bind(auth.actor())
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    if hit.rows_affected() == 0 {
        return Err(ApiError::NotFound);
    }
    Ok(StatusCode::NO_CONTENT)
}
