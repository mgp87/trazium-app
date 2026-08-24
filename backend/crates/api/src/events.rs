//! Appending to the chain, and reading it back.
//!
//! One writer path, and it is a transaction:
//!
//!   1. take the run's `chain_heads` row — an upsert that returns the current
//!      head is also the row lock, so two concurrent appends to the same run
//!      serialise here rather than racing for a `seq`;
//!   2. hash the event onto that head;
//!   3. insert the event and move the head, in the same transaction.
//!
//! A crash between 2 and 3 leaves the head where it was and the event unwritten
//! — there is no state where the chain has a gap, and none where two events
//! claim the same `seq`. The app role holds no UPDATE or DELETE on `events`
//! (0007), so this file is the only way an event can come to exist, and no
//! file at all can change one afterwards.

use axum::{
    Json,
    extract::{Path, Query, State},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, PgPool, Row};
use trazium_core::{
    canon,
    event::{Event, GENESIS},
    payload::PayloadStore,
};
use uuid::Uuid;

use crate::{
    auth::{Principal, Scope},
    db,
    error::{ApiError, ApiResult},
};

/// What a caller supplies. Everything else about an event — its `seq`, its
/// place in the chain, when it happened — is decided here, because those are
/// exactly the fields a caller must not be able to choose.
pub struct NewEvent {
    pub run_id: Uuid,
    pub event_type: String,
    pub actor: String,
    pub node: Option<String>,
    pub payload: serde_json::Value,
}

/// The stored event, as `/v1` renders it. Field names match what the app's
/// seam already expects (`lib/api/types.ts`), so wiring the UI is a swap of
/// the fixture for a fetch, not a reshape.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredEvent {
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payload: Option<serde_json::Value>,
}

/// Append one event to a run's chain. Runs inside the caller's transaction:
/// the projection a handler updates and the event that justifies it must land
/// together or not at all.
/// Above this, the payload lives in the store and the row keeps only its hash.
/// Small enough that an ordinary step's input still travels with the event and
/// costs no second round trip; large enough that nothing a person would call
/// small ever crosses it.
const INLINE_MAX: usize = 32 * 1024;

pub async fn append(
    tx: &mut PgConnection,
    store: &PayloadStore,
    org_id: Uuid,
    new: NewEvent,
) -> ApiResult<StoredEvent> {
    /* The canonical bytes are what gets hashed AND what gets stored, so a
    spilled payload has the same address either way — the event does not
    record where its payload ended up, and does not need to. */
    let canonical = canon::canonicalise(&new.payload)
        .map_err(|e| ApiError::BadRequest(format!("payload cannot be canonicalised: {e}")))?;
    let payload_hash = canon::hash_bytes(canonical.as_bytes());
    let payload_bytes = canonical.len() as i32;

    let inline = if canonical.len() <= INLINE_MAX {
        Some(&new.payload)
    } else {
        let stored = store.put(canonical.as_bytes()).await?;
        debug_assert_eq!(stored, payload_hash, "the store addresses by the same hash");
        None
    };

    /* The upsert IS the lock. `DO UPDATE ... seq = chain_heads.seq` writes
    nothing new but takes the row, which is what a plain DO NOTHING would
    not do — and DO NOTHING returns no row, so the head would be invisible
    to the very transaction that needs it. */
    let head = sqlx::query(
        "INSERT INTO chain_heads (org_id, run_id, seq, event_hash)
         VALUES ($1, $2, 0, $3)
         ON CONFLICT (org_id, run_id) DO UPDATE SET seq = chain_heads.seq
         RETURNING seq, event_hash",
    )
    .bind(org_id)
    .bind(new.run_id)
    .bind(GENESIS)
    .fetch_one(&mut *tx)
    .await?;

    let prev_hash: String = head.get("event_hash");
    let seq: i64 = head.get::<i64, _>("seq") + 1;

    let event = Event {
        org_id,
        run_id: new.run_id,
        seq,
        event_type: new.event_type,
        actor: new.actor,
        node: new.node,
        payload_hash,
        payload_bytes,
        created_at: trazium_core::event::now(),
    };
    let event_hash = event
        .chain(&prev_hash)
        .map_err(|e| ApiError::BadRequest(format!("event cannot be canonicalised: {e}")))?;

    sqlx::query(
        "INSERT INTO events (org_id, run_id, seq, event_type, actor, node,
                             payload, payload_hash, payload_bytes,
                             prev_hash, event_hash, created_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)",
    )
    .bind(event.org_id)
    .bind(event.run_id)
    .bind(event.seq)
    .bind(&event.event_type)
    .bind(&event.actor)
    .bind(&event.node)
    // NULL when the payload went to the store: the hash below is its address
    // there, and it is inside the hashed event either way, so where the bytes
    // live changes nothing about what the chain covers.
    .bind(inline)
    .bind(&event.payload_hash)
    .bind(event.payload_bytes)
    .bind(&prev_hash)
    .bind(&event_hash)
    .bind(event.created_at)
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "UPDATE chain_heads SET seq = $3, event_hash = $4, updated_at = now()
         WHERE org_id = $1 AND run_id = $2",
    )
    .bind(org_id)
    .bind(new.run_id)
    .bind(seq)
    .bind(&event_hash)
    .execute(&mut *tx)
    .await?;

    Ok(StoredEvent {
        seq: event.seq,
        run_id: event.run_id,
        event_type: event.event_type,
        actor: event.actor,
        node: event.node,
        payload_hash: event.payload_hash,
        payload_bytes: event.payload_bytes,
        prev_hash,
        event_hash,
        created_at: event.created_at,
        payload: inline.is_some().then_some(new.payload),
    })
}

#[derive(Debug, Deserialize)]
pub struct Page {
    /// Exclusive: pass the `seq` of the last event you saw.
    #[serde(default)]
    pub after: i64,
    pub limit: Option<i64>,
}

const DEFAULT_LIMIT: i64 = 200;
const MAX_LIMIT: i64 = 1000;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EventPage {
    pub events: Vec<StoredEvent>,
    /// The `after` for the next call, or null when the end has been reached.
    pub next_after: Option<i64>,
}

/// `GET /v1/runs/{id}/events` — the run's chain in `seq` order.
///
/// Paginated by `seq` rather than by offset: the log only ever grows at the
/// end, so a cursor cannot skip or repeat a row the way an offset can.
pub async fn list(
    State(pool): State<PgPool>,
    auth: Principal,
    Path(run_id): Path<Uuid>,
    Query(page): Query<Page>,
) -> ApiResult<Json<EventPage>> {
    auth.require(Scope::Read)?;
    let limit = page.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);

    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;
    let events = fetch(&mut tx, run_id, page.after, limit).await?;
    tx.commit().await?;

    /* A run with no events is a run that does not exist as far as the log is
    concerned — and RLS makes another tenant's run look the same way. */
    if events.is_empty() && page.after == 0 {
        return Err(ApiError::NotFound);
    }

    let next_after = (events.len() as i64 == limit).then(|| events[events.len() - 1].seq);
    Ok(Json(EventPage { events, next_after }))
}

pub async fn fetch(
    tx: &mut PgConnection,
    run_id: Uuid,
    after: i64,
    limit: i64,
) -> ApiResult<Vec<StoredEvent>> {
    let rows = sqlx::query(
        "SELECT seq, run_id, event_type, actor, node, payload, payload_hash,
                payload_bytes, prev_hash, event_hash, created_at
         FROM events
         WHERE run_id = $1 AND seq > $2
         ORDER BY seq
         LIMIT $3",
    )
    .bind(run_id)
    .bind(after)
    .bind(limit)
    .fetch_all(&mut *tx)
    .await?;

    Ok(rows
        .into_iter()
        .map(|r| StoredEvent {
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
            payload: r.get("payload"),
        })
        .collect())
}
