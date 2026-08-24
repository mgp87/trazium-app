//! `verify(run)` — the promise the whole product rests on, made checkable.
//!
//! Two independent things can be tampered with, so there are two checks:
//!
//!   `chain.walk`      recomputes every `event_hash` from the stored fields and
//!                     its predecessor. Catches an edited row, a deleted event,
//!                     a reordered one, and a rewritten `chain_heads`.
//!   `payload.rehash`  rehashes the bytes each event points at. Catches a blob
//!                     rewritten in object storage, which the walk alone cannot
//!                     see — the event still hashes correctly, it is the thing
//!                     it names that changed.
//!
//! A failure names the exact `seq`, with what was expected and what was found.
//! "Something is wrong somewhere in this run" is not evidence; "event 42 says
//! it hashes to X and hashes to Y" is.
//!
//! The report is itself part of the record: every invocation writes a
//! `verifications` row, and the app role cannot update or delete those (0007).

use axum::{Json, extract::Path, extract::State};
use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::{PgConnection, PgPool};
use std::sync::Arc;
use trazium_runtime::events::{StoredEvent, fetch};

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

#[derive(Debug, Serialize)]
pub struct Check {
    pub name: &'static str,
    pub verdict: &'static str,
    pub detail: String,
}

impl Check {
    fn pass(name: &'static str, detail: impl Into<String>) -> Self {
        Self {
            name,
            verdict: "pass",
            detail: detail.into(),
        }
    }
    fn fail(name: &'static str, detail: impl Into<String>) -> Self {
        Self {
            name,
            verdict: "fail",
            detail: detail.into(),
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VerifyReport {
    pub run_id: Uuid,
    pub checks: Vec<Check>,
    /// 0 or 1 — a number for `trazium verify` to exit with, so a pipeline can
    /// gate on the chain without parsing anything.
    pub exit_code: i32,
    pub chain_head: String,
    pub ran_at: DateTime<Utc>,
    /// The first `seq` that failed, if one did.
    pub diverges_at: Option<i64>,
}

/// How many events are held in memory at once. A run of 200 steps fits in one
/// batch; a pathological one still verifies without the process growing to the
/// size of its own log.
const BATCH: i64 = 1_000;

pub async fn verify(
    tx: &mut PgConnection,
    store: &PayloadStore,
    org_id: Uuid,
    run_id: Uuid,
) -> ApiResult<VerifyReport> {
    let mut prev = GENESIS.to_string();
    let mut after = 0i64;
    let mut expected_seq = 1i64;
    let mut counted = 0i64;

    let mut walk: Option<(i64, String)> = None; // (seq, detail)
    let mut payloads: Option<(i64, String)> = None;

    loop {
        let batch = fetch(&mut *tx, run_id, after, BATCH).await?;
        if batch.is_empty() {
            break;
        }

        for e in &batch {
            counted += 1;

            /* Gaps are their own kind of tampering: an event removed from the
            middle leaves the next one's prev_hash pointing at something no
            longer there, but a run truncated at the end would otherwise
            walk cleanly to a shorter chain. */
            if walk.is_none() && e.seq != expected_seq {
                walk = Some((
                    e.seq,
                    format!("expected seq {expected_seq}, found {}", e.seq),
                ));
            }
            expected_seq = e.seq + 1;

            let recomputed = rebuild(org_id, e)
                .chain(&prev)
                .map_err(|err| ApiError::BadRequest(format!("event {}: {err}", e.seq)))?;

            if walk.is_none() && recomputed != e.event_hash {
                walk = Some((
                    e.seq,
                    format!(
                        "stored {}, recomputed {}",
                        short(&e.event_hash),
                        short(&recomputed)
                    ),
                ));
            }
            prev = e.event_hash.clone();

            if payloads.is_none()
                && let Err(detail) = check_payload(store, e).await
            {
                payloads = Some((e.seq, detail));
            }
        }

        after = batch[batch.len() - 1].seq;
        if (batch.len() as i64) < BATCH {
            break;
        }
    }

    if counted == 0 {
        return Err(ApiError::NotFound);
    }

    // The head is what an export and every future append chain onto, so a head
    // that disagrees with the last event is a divergence even when every link
    // recomputes.
    let stored_head: Option<(i64, String)> =
        sqlx::query_as("SELECT seq, event_hash FROM chain_heads WHERE run_id = $1")
            .bind(run_id)
            .fetch_optional(&mut *tx)
            .await?;

    if walk.is_none()
        && let Some((head_seq, head_hash)) = &stored_head
        && (*head_seq != counted || *head_hash != prev)
    {
        walk = Some((
            *head_seq,
            format!(
                "the chain ends at seq {counted} ({}), the head claims seq {head_seq} ({})",
                short(&prev),
                short(head_hash)
            ),
        ));
    }

    let checks = vec![
        match &walk {
            None => Check::pass(
                "chain.walk",
                format!(
                    "{counted} event{} recompute{} from the first forward",
                    if counted == 1 { "" } else { "s" },
                    if counted == 1 { "s" } else { "" }
                ),
            ),
            Some((seq, detail)) => Check::fail("chain.walk", format!("seq {seq}: {detail}")),
        },
        match &payloads {
            None => Check::pass(
                "payload.rehash",
                format!(
                    "{counted} payload{} match{} their hash",
                    if counted == 1 { "" } else { "s" },
                    if counted == 1 { "es" } else { "" }
                ),
            ),
            Some((seq, detail)) => Check::fail("payload.rehash", format!("seq {seq}: {detail}")),
        },
    ];

    let diverges_at = match (&walk, &payloads) {
        (Some((a, _)), Some((b, _))) => Some(*a.min(b)),
        (Some((seq, _)), None) | (None, Some((seq, _))) => Some(*seq),
        (None, None) => None,
    };
    let exit_code = i32::from(diverges_at.is_some());

    let report = VerifyReport {
        run_id,
        checks,
        exit_code,
        chain_head: prev,
        ran_at: Utc::now(),
        diverges_at,
    };
    record(&mut *tx, org_id, &report).await?;
    Ok(report)
}

/// The event as it was hashed, rebuilt from what the row now says. If a field
/// was edited, this is where the difference enters.
fn rebuild(org_id: Uuid, e: &StoredEvent) -> Event {
    Event {
        org_id,
        run_id: e.run_id,
        seq: e.seq,
        event_type: e.event_type.clone(),
        actor: e.actor.clone(),
        node: e.node.clone(),
        payload_hash: e.payload_hash.clone(),
        payload_bytes: e.payload_bytes,
        created_at: e.created_at,
    }
}

/// `Err(detail)` when the bytes an event points at are not the bytes it names.
async fn check_payload(store: &PayloadStore, e: &StoredEvent) -> Result<(), String> {
    match &e.payload {
        // Inline: the row itself carries the payload, so rehash it in place.
        Some(payload) => {
            let actual = canon::hash(payload).map_err(|err| err.to_string())?;
            if actual != e.payload_hash {
                return Err(format!(
                    "the inline payload hashes to {}, the event names {}",
                    short(&actual),
                    short(&e.payload_hash)
                ));
            }
            Ok(())
        }
        // Spilled: the store rehashes on the way out, so a rewritten blob comes
        // back as an error rather than as bytes.
        None => match store.get(&e.payload_hash).await {
            Ok(_) => Ok(()),
            Err(err) => Err(err.to_string()),
        },
    }
}

fn short(hash: &str) -> String {
    hash.chars().take(12).collect()
}

async fn record(tx: &mut PgConnection, org_id: Uuid, report: &VerifyReport) -> ApiResult<()> {
    sqlx::query(
        "INSERT INTO verifications (org_id, run_id, exit_code, chain_head, checks)
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(org_id)
    .bind(report.run_id)
    .bind(report.exit_code)
    .bind(&report.chain_head)
    .bind(serde_json::to_value(&report.checks).expect("checks serialise"))
    .execute(&mut *tx)
    .await?;

    /* The projection, when there is one. A run verified before its row exists
    — or an ingested run that never had one — is not an error here: the log
    is the truth, `runs` is a convenience. */
    sqlx::query("UPDATE runs SET chain_ok = $2, diverges_at = $3 WHERE id = $1")
        .bind(report.run_id)
        .bind(report.exit_code == 0)
        .bind(report.diverges_at)
        .execute(&mut *tx)
        .await?;

    Ok(())
}

/// `POST /v1/runs/{id}/verify`
///
/// Scoped `read`, deliberately. Verification writes a `verifications` row, but
/// that row is the audit trail of a read, not a change to anyone's data —
/// requiring `write` would push customers to hand their CI a token that can
/// actually change things, which is the worse outcome.
pub async fn run(
    State(pool): State<PgPool>,
    State(store): State<Arc<PayloadStore>>,
    auth: Principal,
    Path(run_id): Path<Uuid>,
) -> ApiResult<Json<VerifyReport>> {
    auth.require(Scope::Read)?;

    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;
    let report = verify(&mut tx, &store, auth.org_id(), run_id).await?;
    tx.commit().await?;

    Ok(Json(report))
}
