//! Letting go of old runs.
//!
//! This is the only thing in the product that deletes evidence, which makes it
//! the one place where being careless would undo everything else. Two rules,
//! and the first is the whole design:
//!
//! **A run goes whole or not at all.** Every event carries the hash of the one
//! before it. Delete the first fifty events of a chain and the rest are still
//! there, still hashed, and no longer verifiable — `verify` would report a
//! divergence at the first surviving event and it would be *right*. A retention
//! policy that manufactures divergences is a policy that teaches customers to
//! ignore them, which costs more than the disk ever saved.
//!
//! **A run still going is not old.** Age is measured from when a run started,
//! because that is what a retention window means to somebody reading a
//! contract — but only runs that have finished are eligible. A three-day
//! approval sitting in somebody's inbox is not expired evidence; it is work.
//!
//! The deletion itself is recorded. `retention.applied` lands in the
//! organisation's own chain with what went and why, so a gap in the history has
//! an explanation sitting next to it rather than being a gap somebody finds and
//! has to ask about.

use chrono::{Duration, Utc};
use serde_json::json;
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::EngineError;

/// What one organisation's sweep did.
#[derive(Debug, Default, Clone, Copy)]
pub struct Swept {
    pub runs: i64,
    pub events: i64,
}

/// Expire what is past every organisation's window.
///
/// Runs before anybody has signed in, like recovery and the reaper, so the
/// organisations come from a function that returns ids and nothing else.
pub async fn sweep(
    pool: &PgPool,
    store: &trazium_core::payload::PayloadStore,
) -> Result<Swept, EngineError> {
    let windows = sqlx::query("SELECT out_org_id, out_days FROM app_retention_windows()")
        .fetch_all(pool)
        .await?;

    let mut total = Swept::default();
    for row in windows {
        let org_id: Uuid = row.get("out_org_id");
        let days: i32 = row.get("out_days");
        /* Zero or less would mean "keep nothing", which no plan should say by
        accident — a misconfigured column must not delete a customer's
        history. */
        if days <= 0 {
            continue;
        }

        let swept = expire(pool, store, org_id, days).await?;
        total.runs += swept.runs;
        total.events += swept.events;
    }
    Ok(total)
}

/// One organisation, in batches, until nothing is left to expire.
pub async fn expire(
    pool: &PgPool,
    store: &trazium_core::payload::PayloadStore,
    org_id: Uuid,
    days: i32,
) -> Result<Swept, EngineError> {
    let before = Utc::now() - Duration::days(days as i64);
    let mut swept = Swept::default();

    /* In batches, because a first sweep over a year of history should be many
    small transactions rather than one that holds locks while a customer's
    runs queue behind it. The bound is a safety net rather than a plan: it
    stops a loop that is not converging from running all night. */
    for _ in 0..200 {
        let row = sqlx::query("SELECT out_runs, out_events FROM app_expire_runs($1, $2, 500)")
            .bind(org_id)
            .bind(before)
            .fetch_one(pool)
            .await?;

        let runs: i64 = row.get("out_runs");
        if runs == 0 {
            break;
        }
        swept.runs += runs;
        swept.events += row.get::<i64, _>("out_events");
    }

    /* The gap gets an explanation, in the same chain as everything else about
    this organisation. A history that simply stops in March is a history
    somebody has to ask about; one that says what was dropped and by which
    rule answers the question before it is asked. */
    if swept.runs > 0 {
        let mut tx = crate::engine::tenant_tx(pool, org_id).await?;
        crate::events::append(
            &mut tx,
            store,
            org_id,
            crate::events::NewEvent {
                run_id: trazium_core::event::control_run(org_id),
                event_type: "retention.applied".into(),
                actor: "system".into(),
                node: None,
                payload: json!({
                    "runs": swept.runs,
                    "events": swept.events,
                    "older_than": before,
                    "retention_days": days,
                }),
            },
        )
        .await?;
        tx.commit().await?;
    }

    Ok(swept)
}

/// How often the sweep runs.
///
/// Nightly would be the obvious answer and is the wrong one for a process that
/// might be restarted at any hour: a deployment at 23:50 that misses its own
/// window keeps a day of history it should not, every day, until somebody
/// notices. Every six hours costs four cheap queries and has no such edge.
const EVERY: std::time::Duration = std::time::Duration::from_secs(6 * 60 * 60);

/// Start the sweeper. One per process is fine — the function it calls takes
/// what it deletes in one transaction, so two of them racing simply find
/// nothing the second time.
pub fn start(pool: PgPool, store: trazium_core::payload::PayloadStore) {
    tokio::spawn(async move {
        loop {
            match sweep(&pool, &store).await {
                Ok(Swept { runs: 0, .. }) => {}
                Ok(swept) => tracing::info!(
                    runs = swept.runs,
                    events = swept.events,
                    "expired what was past its window"
                ),
                Err(e) => tracing::error!(error = %e, "the retention sweep failed"),
            }
            tokio::time::sleep(EVERY).await;
        }
    });
}
