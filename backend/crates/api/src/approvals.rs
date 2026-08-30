//! `/v1/approvals` — the decisions a person owes a run.
//!
//! A parked run holds no concurrency slot: the worker released its claim when
//! the engine stopped, so a workflow waiting three days for a manager costs a
//! customer nothing and blocks nobody. Deciding re-queues it, and a worker picks
//! it up like any other work.
//!
//! Two ways to decide, because both exist in the world. A person signed into the
//! app, or a system holding a key — that is the ordinary path. And a link in an
//! email, carrying a token signed for exactly one approval: somebody forwarding
//! that email hands over one decision, not an account.
//!
//! The decision is evidence. `approval.granted` / `approval.denied` carry the
//! actor and the comment, in the same chain as the step they answer, so "who
//! approved this, and what were they shown?" is answerable by somebody who was
//! not there.

use axum::{
    Json,
    extract::{Path, Query, State},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, Row};
/* Re-exported so a caller that has an approval can build the link a person
clicks without reaching past this module for it. */
pub use trazium_runtime::notify::link_token;
use trazium_runtime::notify::token_matches;
use uuid::Uuid;

use crate::{
    auth::{Principal, Scope},
    db,
    error::{ApiError, ApiResult},
};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Approval {
    pub run_id: Uuid,
    pub seq: i64,
    pub workflow: String,
    pub env: String,
    pub node: String,
    pub question: String,
    pub summary: String,
    pub requested_at: DateTime<Utc>,
    /// How long it has been waiting, which is what an inbox sorts by.
    pub waiting_ms: i64,
}

/* The link token lives in `trazium_runtime::notify`, beside the email that
carries it — one place that knows how a link is made, and one that knows how
it is checked. */

/// `GET /v1/approvals` — what is waiting, oldest first.
pub async fn list(State(pool): State<PgPool>, auth: Principal) -> ApiResult<Json<Vec<Approval>>> {
    auth.require(Scope::Read)?;

    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;
    let rows = sqlx::query(
        "SELECT run_id, seq, workflow_slug, env_slug, node, question, summary, requested_at
           FROM approvals
          WHERE decided_at IS NULL
          ORDER BY requested_at",
    )
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;

    Ok(Json(
        rows.into_iter()
            .map(|r| {
                let requested_at: DateTime<Utc> = r.get("requested_at");
                Approval {
                    run_id: r.get("run_id"),
                    seq: r.get("seq"),
                    workflow: r.get("workflow_slug"),
                    env: r.get("env_slug"),
                    node: r.get("node"),
                    question: r.get("question"),
                    summary: r.get("summary"),
                    requested_at,
                    waiting_ms: (Utc::now() - requested_at).num_milliseconds(),
                }
            })
            .collect(),
    ))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Decision {
    /// `granted` or `denied`. The definition's edges carry these as labels, so
    /// a workflow decides what each one means.
    pub decision: String,
    #[serde(default)]
    pub comment: String,
}

#[derive(Debug, Deserialize)]
pub struct TokenQuery {
    /// From an email link. Signed for one approval and nothing else.
    pub token: Option<String>,
}

/// `POST /v1/approvals/{run}/{seq}`
///
/// Takes a signed-in person, an API key with `write`, or a one-approval token
/// from an email link. Whichever it was is what the event records.
pub async fn decide(
    State(pool): State<PgPool>,
    principal: Option<Principal>,
    Path((run_id, seq)): Path<(Uuid, i64)>,
    Query(query): Query<TokenQuery>,
    /* Bytes rather than `Json<Decision>`, so that who is asking is settled
    before what they sent is parsed. As an extractor the body is read first,
    and a stranger with a malformed one would be told it was malformed —
    which is a different answer from "not for you", and answering it tells
    somebody with no credential that this endpoint exists. */
    body: axum::body::Bytes,
) -> ApiResult<Json<serde_json::Value>> {
    let (org_id, actor) = match (&principal, query.token.as_deref()) {
        (Some(who), _) => {
            who.require(Scope::Write)?;
            (who.org_id(), who.actor())
        }
        (None, Some(token)) => {
            let org_id = org_of_run(&pool, run_id).await?;
            if !token_matches(org_id, run_id, seq, token) {
                return Err(ApiError::Unauthenticated);
            }
            (org_id, "link".to_string())
        }
        (None, None) => return Err(ApiError::Unauthenticated),
    };

    let input: Decision = serde_json::from_slice(&body)
        .map_err(|e| ApiError::BadRequest(format!("this is not a decision: {e}")))?;
    if !matches!(input.decision.as_str(), "granted" | "denied") {
        return Err(ApiError::BadRequest(
            "a decision is `granted` or `denied`".into(),
        ));
    }

    let mut tx = db::tenant_tx(&pool, &org_id.to_string()).await?;
    let node: Option<String> = sqlx::query_scalar(
        "UPDATE approvals
            SET decision = $3, decided_by = $4, reason = $5, decided_at = now()
          WHERE run_id = $1 AND seq = $2 AND decided_at IS NULL
      RETURNING node",
    )
    .bind(run_id)
    .bind(seq)
    .bind(&input.decision)
    .bind(&actor)
    .bind(&input.comment)
    .fetch_optional(&mut *tx)
    .await?;

    /* Already decided, or never there, or another tenant's. One answer for all
    three: a second click on an email link should not tell somebody what the
    first one did. */
    let Some(node) = node else {
        return Err(ApiError::NotFound);
    };

    /* Back into the queue, where a worker picks it up like any other work. The
    engine reads the decision, writes the event, and leaves by the edge the
    definition labelled with it. */
    trazium_runtime::queue::enqueue(&mut tx, org_id, run_id).await?;
    sqlx::query("UPDATE runs SET state = 'pending' WHERE id = $1")
        .bind(run_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;

    Ok(Json(serde_json::json!({
        "runId": run_id,
        "seq": seq,
        "node": node,
        "decision": input.decision,
        "decidedBy": actor,
    })))
}

/// Which tenant a run belongs to, before any tenant is known.
///
/// The token path only: an email link carries no session, so the run has to say
/// whose it is before a signature can be checked against it. Narrow on purpose
/// — a run id in, an organisation out, and the signature still has to hold.
async fn org_of_run(pool: &PgPool, run_id: Uuid) -> ApiResult<Uuid> {
    sqlx::query_scalar("SELECT out_org_id FROM app_org_of_run($1)")
        .bind(run_id)
        .fetch_optional(pool)
        .await?
        .ok_or(ApiError::NotFound)
}

/// Overdue approvals, swept back into the queue.
///
/// A timeout is a decision the definition made in advance, so it is recorded
/// like any other — actor `timeout`, and the run leaves by whichever edge
/// `denied` is labelled on. A definition that drew no such edge fails, which is
/// the honest outcome: nobody said what to do.
pub async fn sweep_overdue(pool: &PgPool) -> ApiResult<u64> {
    let overdue =
        sqlx::query("SELECT out_run_id, out_org_id, out_seq FROM app_overdue_approvals()")
            .fetch_all(pool)
            .await?;

    let mut swept = 0;
    for row in overdue {
        let (run_id, org_id, seq): (Uuid, Uuid, i64) = (
            row.get("out_run_id"),
            row.get("out_org_id"),
            row.get("out_seq"),
        );

        let mut tx = db::tenant_tx(pool, &org_id.to_string()).await?;
        let taken = sqlx::query(
            "UPDATE approvals
                SET decision = 'denied', decided_by = 'timeout',
                    reason = 'nobody decided in time', decided_at = now()
              WHERE run_id = $1 AND seq = $2 AND decided_at IS NULL",
        )
        .bind(run_id)
        .bind(seq)
        .execute(&mut *tx)
        .await?;

        if taken.rows_affected() == 1 {
            trazium_runtime::queue::enqueue(&mut tx, org_id, run_id).await?;
            sqlx::query("UPDATE runs SET state = 'pending' WHERE id = $1")
                .bind(run_id)
                .execute(&mut *tx)
                .await?;
            swept += 1;
        }
        tx.commit().await?;
    }
    Ok(swept)
}
