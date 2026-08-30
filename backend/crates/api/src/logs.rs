//! `/v1/logs` — the chain across every run, newest first.
//!
//! `/v1/runs/{id}/events` answers "what happened in this run?". This answers
//! the question somebody arrives with when they do not know which run yet: a
//! customer says something went wrong this morning, and the way in is the log
//! itself rather than a list of runs to open one at a time.
//!
//! Newest first, and paginated by position rather than by offset — an offset
//! into a table that grows at the head walks backwards while somebody reads
//! it, and shows a row twice or not at all.
//!
//! The cursor is the whole of the sort key, `(created_at, run_id, seq)`, and
//! not just the timestamp. Two events written in the same microsecond are not
//! rare — a step completing and a run completing after it — and a cursor that
//! carried only the time would either drop the second one or repeat it,
//! depending on which side of the `<` it fell.
//!
//! Every filter is a bound parameter against `($n IS NULL OR …)`: one plan,
//! one prepared statement, and no way for a filter to be concatenated into SQL
//! by accident. The free-text search is deliberately narrow — the event's own
//! metadata, never its payload, because a payload is a customer's data and a
//! search that reaches into it is an exfiltration primitive with a text box.
//!
//! The run id matches by prefix rather than by substring. A uuid is hex, so a
//! four-letter word made of hex digits — `ada`, `dead`, `cafe` — appears
//! inside unrelated ids often enough to be a nuisance, and somebody searching
//! for an id has one in their clipboard or the first characters the app showed
//! them. A prefix answers that; a substring answers it and several others.

use axum::{
    Json,
    extract::{Query, State},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::{
    auth::{Principal, Scope},
    db,
    error::{ApiError, ApiResult},
};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogQuery {
    /// Free text over the event's type, node, actor and run id.
    pub q: Option<String>,
    pub workflow: Option<String>,
    pub env: Option<String>,
    #[serde(rename = "type")]
    pub event_type: Option<String>,
    /// Only events belonging to runs whose chain does not add up.
    pub diverged_only: Option<bool>,
    /// From the previous page's `nextBefore`. Exclusive, and opaque:
    /// `<rfc3339>|<run id>|<seq>`.
    pub before: Option<String>,
    pub limit: Option<i64>,
}

const DEFAULT_LIMIT: i64 = 200;
const MAX_LIMIT: i64 = 1000;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogLine {
    pub seq: i64,
    pub run_id: Uuid,
    #[serde(rename = "type")]
    pub event_type: String,
    pub actor: String,
    pub node: Option<String>,
    pub payload_hash: String,
    pub payload_bytes: i32,
    pub prev_hash: String,
    pub event_hash: String,
    pub created_at: DateTime<Utc>,
    /// The run this belongs to, so a line reads without a second lookup.
    pub workflow: String,
    pub workflow_name: String,
    pub env: String,
    pub run_state: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogPage {
    pub lines: Vec<LogLine>,
    /// Pass as `before` for the next page. Null at the end of the log.
    pub next_before: Option<String>,
}

/// `GET /v1/logs`
pub async fn list(
    State(pool): State<PgPool>,
    auth: Principal,
    Query(query): Query<LogQuery>,
) -> ApiResult<Json<LogPage>> {
    auth.require(Scope::Read)?;
    let limit = query.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
    let cursor = query.before.as_deref().map(parse_cursor).transpose()?;

    /* The payload is not selected at all. A log view lists what happened and
    who did it; reading what a step carried is `/v1/payloads/{hash}`, one
    payload at a time, for the one somebody actually opened. */
    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;
    let rows = sqlx::query(
        "SELECT e.seq, e.run_id, e.event_type, e.actor, e.node, e.payload_hash,
                e.payload_bytes, e.prev_hash, e.event_hash, e.created_at,
                r.workflow_slug, w.name AS workflow_name, r.env_slug,
                r.state::text AS run_state
           FROM events e
           JOIN runs r ON r.id = e.run_id
           JOIN workflows w ON w.org_id = r.org_id AND w.slug = r.workflow_slug
          WHERE ($1::text      IS NULL OR r.workflow_slug = $1)
            AND ($2::text      IS NULL OR r.env_slug = $2)
            AND ($3::text      IS NULL OR e.event_type = $3)
            AND ($4::bool      IS NOT TRUE OR r.chain_ok IS FALSE)
            AND ($5::timestamptz IS NULL OR
                 (e.created_at, e.run_id, e.seq) < ($5, $8::uuid, $9::bigint))
            AND ($6::text      IS NULL OR
                 e.event_type ILIKE '%' || $6 || '%' OR
                 e.actor      ILIKE '%' || $6 || '%' OR
                 e.node       ILIKE '%' || $6 || '%' OR
                 e.run_id::text LIKE $6 || '%')
          ORDER BY e.created_at DESC, e.run_id DESC, e.seq DESC
          LIMIT $7",
    )
    .bind(query.workflow.filter(|w| w != "all"))
    .bind(query.env.filter(|e| e != "all"))
    .bind(query.event_type.filter(|t| t != "all"))
    .bind(query.diverged_only)
    .bind(cursor.map(|c| c.0))
    .bind(
        query
            .q
            .map(|q| q.trim().to_string())
            .filter(|q| !q.is_empty()),
    )
    .bind(limit)
    .bind(cursor.map(|c| c.1))
    .bind(cursor.map(|c| c.2))
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;

    let lines: Vec<LogLine> = rows
        .iter()
        .map(|r| LogLine {
            seq: r.get("seq"),
            run_id: r.get("run_id"),
            event_type: r.get("event_type"),
            actor: r.get("actor"),
            node: r.get("node"),
            payload_hash: r.get("payload_hash"),
            payload_bytes: r.get("payload_bytes"),
            prev_hash: r.get("prev_hash"),
            event_hash: r.get("event_hash"),
            created_at: r.get("created_at"),
            workflow: r.get("workflow_slug"),
            workflow_name: r.get("workflow_name"),
            env: r.get("env_slug"),
            run_state: r.get("run_state"),
        })
        .collect();

    /* Only when the page was full. A short page is the end of the log, and a
    cursor handed back there would fetch the same nothing forever. */
    let next_before = (lines.len() as i64 == limit)
        .then(|| lines.last().map(cursor_of))
        .flatten();

    Ok(Json(LogPage { lines, next_before }))
}

/// The sort key of one line, as the cursor a caller passes back.
fn cursor_of(line: &LogLine) -> String {
    format!(
        "{}|{}|{}",
        line.created_at.to_rfc3339(),
        line.run_id,
        line.seq
    )
}

/// And back again. A cursor is this API's own output, so anything else is a
/// caller who built one — which is a request error, not a page of nothing.
fn parse_cursor(raw: &str) -> ApiResult<(DateTime<Utc>, Uuid, i64)> {
    let mut parts = raw.split('|');
    let parsed = (|| {
        let at: DateTime<Utc> = DateTime::parse_from_rfc3339(parts.next()?).ok()?.into();
        let run: Uuid = parts.next()?.parse().ok()?;
        let seq: i64 = parts.next()?.parse().ok()?;
        parts.next().is_none().then_some((at, run, seq))
    })();

    parsed.ok_or_else(|| ApiError::BadRequest("`before` is a cursor from a previous page".into()))
}
