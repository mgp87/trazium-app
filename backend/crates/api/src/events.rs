//! Reading a run's chain back over HTTP.
//!
//! The append itself lives in `trazium_runtime::events` — the engine is what
//! writes most of them, and one writer path means one file.
//!
//! Original notes on why the append is shaped the way it is:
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
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use trazium_runtime::events::{StoredEvent, fetch};
use uuid::Uuid;

use crate::{
    auth::{Principal, Scope},
    db,
    error::{ApiError, ApiResult},
};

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
