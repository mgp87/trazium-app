//! The queue, and the workers that drain it.
//!
//! A run is enqueued in the same transaction that creates it, so there is no
//! state where a run exists and nothing is going to pick it up. Workers claim
//! with `FOR UPDATE SKIP LOCKED` and a per-tenant advisory lock (0013), which is
//! what makes "three slots" mean three rather than three-ish.
//!
//! Claims are held by a worker, not by a process: `claimed_at` is a row in the
//! database, so a worker that dies leaves a claim that the reaper releases and
//! somebody else picks up. The run itself is already safe to continue — the
//! engine resumes from the log — so releasing a claim is all that is needed.
//!
//! A tenant at its limit is skipped rather than blocking the queue. One busy
//! customer must never be able to stall everybody else's work, which is the
//! whole reason the limit is per tenant and not global.

use std::time::Duration;

use serde_json::Value;
use sqlx::{PgConnection, PgPool, Row};
use trazium_core::{def::Definition, payload::PayloadStore};
use uuid::Uuid;

use crate::{
    EngineError,
    engine::{self, Run},
};

/// Enqueue a run. Called inside the transaction that creates it.
pub async fn enqueue(tx: &mut PgConnection, org_id: Uuid, run_id: Uuid) -> Result<(), EngineError> {
    sqlx::query(
        "INSERT INTO run_queue (org_id, run_id) VALUES ($1, $2)
         ON CONFLICT (run_id) DO NOTHING",
    )
    .bind(org_id)
    .bind(run_id)
    .execute(&mut *tx)
    .await?;
    Ok(())
}

/// What a worker got, if anything was available to it.
pub struct Claim {
    pub run: Run,
    pub def: Definition,
}

pub async fn claim(pool: &PgPool, worker: &str) -> Result<Option<Claim>, EngineError> {
    let row =
        sqlx::query("SELECT out_run_id, out_org_id, out_env, out_content FROM app_claim_run($1)")
            .bind(worker)
            .fetch_optional(pool)
            .await?;

    let Some(row) = row else {
        return Ok(None);
    };
    /* Belt and braces behind the drain. Engaging a switch empties the queue,
    but a run already claimed by another worker is not in it, and a worker that
    picked one up a millisecond before the switch went in would otherwise run
    it to completion. The narrow function answers one boolean and says nothing
    about who stopped it or why — the worker has no tenant yet. */
    let run_id: Uuid = row.get("out_run_id");
    let stopped: bool = sqlx::query_scalar("SELECT app_run_is_stopped($1)")
        .bind(run_id)
        .fetch_one(pool)
        .await?;
    if stopped {
        return Ok(None);
    }

    let content: Value = row.get("out_content");
    let def: Definition = serde_json::from_value(content)
        .map_err(|e| EngineError::Unrunnable(format!("stored definition unreadable: {e}")))?;

    Ok(Some(Claim {
        run: Run {
            id: row.get("out_run_id"),
            org_id: row.get("out_org_id"),
            actor: format!("worker:{worker}"),
            env: row.get("out_env"),
        },
        def,
    }))
}

/// Done with a claim, however it ended. The queue row goes; the run's own
/// outcome is in its chain.
///
/// Tenant-scoped, like every other write: `run_queue` is behind RLS, and a
/// delete with no tenant set would remove nothing and say nothing, leaving the
/// row to look like work in flight forever.
pub async fn release(pool: &PgPool, org_id: Uuid, run_id: Uuid) -> Result<(), EngineError> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(org_id.to_string())
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM run_queue WHERE run_id = $1")
        .bind(run_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

/// How busy a tenant is, and how busy it is allowed to be.
pub async fn slots(pool: &PgPool, org_id: Uuid) -> Result<(i64, i64, i32), EngineError> {
    let row = sqlx::query("SELECT out_running, out_queued, out_concurrency FROM app_slots($1)")
        .bind(org_id)
        .fetch_one(pool)
        .await?;
    Ok((
        row.get("out_running"),
        row.get("out_queued"),
        row.get("out_concurrency"),
    ))
}

/// How long a worker waits before asking again when the queue was empty.
///
/// Long enough that an idle deployment is not a database load generator, short
/// enough that a person pressing "Run now" does not notice. F-022's webhooks
/// will want a notify rather than a poll; a poll is the right amount of
/// machinery until something is actually waiting on the latency.
const IDLE: Duration = Duration::from_millis(250);

/// Run one worker until the process ends.
pub async fn work(pool: PgPool, store: PayloadStore, worker: String) {
    loop {
        match claim(&pool, &worker).await {
            Ok(Some(Claim { run, def })) => {
                let (id, org) = (run.id, run.org_id);
                let input = engine::input_of(&pool, &store, &run)
                    .await
                    .unwrap_or(Value::Null);

                /* Everything this run reports carries which run and whose it
                is. An error that says "connection reset" is a shrug; one that
                names the org and the run is a timeline somebody opens. */
                let span = tracing::info_span!("run", run = %id, org = %org, worker = %worker);
                let _entered = span.enter();

                if let Err(e) = engine::execute(&pool, &store, &run, &def, input).await {
                    /* The run keeps whatever state the engine last wrote. A
                    failure here is this worker's problem — the log already
                    says how far the run got, and the next process to start
                    resumes it. */
                    tracing::error!(error = %e, "the engine gave up on this run");
                }
                if let Err(e) = release(&pool, org, id).await {
                    tracing::error!(error = %e, "could not release the claim");
                }
            }
            Ok(None) => tokio::time::sleep(IDLE).await,
            Err(e) => {
                tracing::error!(error = %e, worker = %worker, "could not claim work");
                tokio::time::sleep(IDLE).await;
            }
        }
    }
}

/// Start `count` workers. They share the pool, and the per-tenant limit is
/// enforced when they claim, not by how many of them there are.
pub fn start(pool: &PgPool, store: &PayloadStore, count: usize) {
    for n in 0..count {
        let pool = pool.clone();
        let store = store.clone();
        let name = format!(
            "{}-{n}",
            std::env::var("HOSTNAME").unwrap_or_else(|_| "worker".into())
        );
        tokio::spawn(work(pool, store, name));
    }
}

/// Release claims held by workers that are not coming back.
///
/// A claim is only a statement that somebody is working on a run. If the
/// process holding it died, the run is still safe — the engine resumes from the
/// log — so the reaper just makes it claimable again.
pub async fn release_stale(pool: &PgPool, older_than: Duration) -> Result<i64, EngineError> {
    /* Through a function, because this runs before anyone has named a tenant
    and has to reach every organisation — the same reason recovery needs one
    (0012). */
    let freed: i64 = sqlx::query_scalar("SELECT app_release_stale_claims($1)")
        .bind(older_than.as_secs_f64())
        .fetch_one(pool)
        .await?;
    Ok(freed)
}
