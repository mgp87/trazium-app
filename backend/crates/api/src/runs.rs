//! `/v1/runs` — starting executions, listing them, stopping them.
//!
//! A run pins the version it executes at the moment it starts. The ref can move
//! a second later and this run still says which definition it ran, because "the
//! workflow was changed afterwards" is the first thing anyone asks when an
//! execution is questioned.
//!
//! Creating a run enqueues it. The request returns as soon as the run and its
//! queue entry exist — in one transaction, so there is no state where a run
//! exists and nothing is going to pick it up — and a worker claims it when the
//! organisation has a slot free. A tenant at its concurrency limit sees its
//! runs wait as `pending`, which is what "queued" means here: the state a run
//! is in before anybody has started it.

use std::sync::Arc;

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, Row};
use trazium_core::{def::Definition, payload::PayloadStore};
use trazium_runtime::{
    EngineError,
    engine::{self, Limits, State as RunState},
    events::{NewEvent, append},
    queue, schedule,
};
use uuid::Uuid;

use crate::{
    auth::{Principal, Scope},
    db,
    error::{ApiError, ApiResult},
};

impl From<EngineError> for ApiError {
    fn from(e: EngineError) -> Self {
        match e {
            EngineError::Db(inner) => ApiError::Internal(inner),
            EngineError::NotFound(_) => ApiError::NotFound,
            // Everything else is something about the request or the definition
            // that the caller can act on.
            other => ApiError::BadRequest(other.to_string()),
        }
    }
}

/// The run as `/v1` renders it. Field for field what the app's seam already
/// expects (`lib/api/types.ts`).
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Run {
    pub id: Uuid,
    pub workflow: String,
    pub workflow_name: String,
    pub env: String,
    pub def_hash: String,
    pub state: String,
    pub trigger: String,
    pub started_at: DateTime<Utc>,
    pub ended_at: Option<DateTime<Utc>>,
    pub duration_ms: Option<i64>,
    pub steps: i32,
    pub chain_ok: Option<bool>,
    pub diverges_at: Option<i64>,
    pub cost_usd: f64,
    pub tokens: i64,
}

const COLUMNS: &str = "r.id, r.workflow_slug, w.name AS workflow_name, r.env_slug, r.def_hash,
     r.state::text AS state, r.trigger::text AS trigger, r.started_at, r.ended_at,
     r.duration_ms, r.steps, r.chain_ok, r.diverges_at, r.cost_usd::text AS cost_usd, r.tokens";

fn row_to_run(r: &sqlx::postgres::PgRow) -> Run {
    Run {
        id: r.get("id"),
        workflow: r.get("workflow_slug"),
        workflow_name: r.get("workflow_name"),
        env: r.get("env_slug"),
        def_hash: r.get("def_hash"),
        state: r.get("state"),
        trigger: r.get("trigger"),
        started_at: r.get("started_at"),
        ended_at: r.get("ended_at"),
        duration_ms: r.get("duration_ms"),
        steps: r.get("steps"),
        chain_ok: r.get("chain_ok"),
        diverges_at: r.get("diverges_at"),
        // `numeric` has no lossless Rust primitive and the JSON it becomes is
        // a float anyway, so it is read as text and parsed once, here.
        cost_usd: r.get::<String, _>("cost_usd").parse().unwrap_or(0.0),
        tokens: r.get("tokens"),
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewRun {
    /// The workflow to run.
    pub workflow: String,
    /// Which environment's pointer to follow. `prod` unless told otherwise —
    /// the same default a person means when they say "run it".
    #[serde(default = "default_env")]
    pub env: String,
    #[serde(default)]
    pub input: serde_json::Value,
}

fn default_env() -> String {
    "prod".into()
}

/// Start a run, whoever asked. The three origins — a person, a schedule, the
/// outside world — differ in how they arrive and in nothing after that: same
/// ref resolution, same pinned version, same queue, and a `trigger` the log
/// records so "who started this?" has an answer.
/// Who is starting a run, where, and with what.
pub struct Start<'a> {
    pub org_id: Uuid,
    pub actor: &'a str,
    pub workflow: &'a str,
    pub env: &'a str,
    /// `manual`, `webhook` or `cron` — one of the schema's `trigger_kind`s.
    pub trigger: &'a str,
    pub input: serde_json::Value,
}

pub async fn start_run(
    tx: &mut sqlx::PgConnection,
    store: &PayloadStore,
    start: Start<'_>,
) -> ApiResult<Uuid> {
    let Start {
        org_id,
        actor,
        workflow,
        env,
        trigger,
        input,
    } = start;

    /* Resolve the ref now and pin it. A run records the definition it ran, not
    the pointer it followed, because the pointer moves. */
    let pinned: Option<(String, serde_json::Value)> = sqlx::query_as(
        "SELECT r.def_hash, d.content
           FROM refs r JOIN definitions d
             ON d.org_id = r.org_id AND d.def_hash = r.def_hash
          WHERE r.workflow_slug = $1 AND r.env_slug = $2",
    )
    .bind(workflow)
    .bind(env)
    .fetch_optional(&mut *tx)
    .await?;

    let Some((def_hash, content)) = pinned else {
        return Err(ApiError::BadRequest(format!(
            "`{workflow}` has nothing promoted to `{env}` — push a definition and promote it first"
        )));
    };

    // Parsed here so a version that cannot be read is refused at the door
    // rather than by a worker nobody is watching.
    let _: Definition = serde_json::from_value(content)
        .map_err(|e| ApiError::BadRequest(format!("stored definition unreadable: {e}")))?;

    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO runs (org_id, workflow_slug, env_slug, def_hash, state, trigger)
         VALUES ($1, $2, $3, $4, 'pending', $5::trigger_kind)
         RETURNING id",
    )
    .bind(org_id)
    .bind(workflow)
    .bind(env)
    .bind(&def_hash)
    .bind(trigger)
    .fetch_one(&mut *tx)
    .await?;

    /* The run and its place in the queue, together. A run that existed without
    a queue entry would be a run nobody was going to start. */
    queue::enqueue(&mut *tx, org_id, id).await?;

    /* The input and the origin go into the run's first event, so the worker
    that picks this up — possibly in another process — needs nothing handed
    to it, and the log answers who started it. */
    engine::start(
        &mut *tx,
        store,
        &engine::Run {
            id,
            org_id,
            actor: actor.to_string(),
            env: env.to_string(),
        },
        serde_json::json!({ "input": input, "trigger": trigger }),
    )
    .await?;

    Ok(id)
}

/// `POST /v1/runs`
pub async fn create(
    State(pool): State<PgPool>,
    State(store): State<Arc<PayloadStore>>,
    auth: Principal,
    Json(input): Json<NewRun>,
) -> ApiResult<(StatusCode, Json<Run>)> {
    auth.require(Scope::Write)?;
    let org_id = auth.org_id();

    let mut tx = db::tenant_tx(&pool, &org_id.to_string()).await?;
    let id = start_run(
        &mut tx,
        &store,
        Start {
            org_id,
            actor: &auth.actor(),
            workflow: &input.workflow,
            env: &input.env,
            trigger: "manual",
            input: input.input,
        },
    )
    .await?;

    let row = sqlx::query(&format!(
        "SELECT {COLUMNS} FROM runs r JOIN workflows w
           ON w.org_id = r.org_id AND w.slug = r.workflow_slug
          WHERE r.id = $1"
    ))
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    let created = row_to_run(&row);
    tx.commit().await?;

    Ok((StatusCode::ACCEPTED, Json(created)))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunQuery {
    pub workflow: Option<String>,
    pub env: Option<String>,
    pub state: Option<String>,
    pub limit: Option<i64>,
}

/// `GET /v1/runs` — newest first.
pub async fn list(
    State(pool): State<PgPool>,
    auth: Principal,
    Query(query): Query<RunQuery>,
) -> ApiResult<Json<Vec<Run>>> {
    auth.require(Scope::Read)?;

    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;
    /* `$n IS NULL OR column = $n` rather than a string built per filter: one
    plan, one prepared statement, and no way to concatenate a filter into
    SQL by accident. */
    let rows = sqlx::query(&format!(
        "SELECT {COLUMNS} FROM runs r JOIN workflows w
           ON w.org_id = r.org_id AND w.slug = r.workflow_slug
          WHERE ($1::text IS NULL OR r.workflow_slug = $1)
            AND ($2::text IS NULL OR r.env_slug = $2)
            AND ($3::text IS NULL OR r.state::text = $3)
          ORDER BY r.started_at DESC
          LIMIT $4"
    ))
    .bind(query.workflow.filter(|w| w != "all"))
    .bind(query.env.filter(|e| e != "all"))
    .bind(query.state.filter(|s| s != "all"))
    .bind(query.limit.unwrap_or(200).clamp(1, 500))
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;

    Ok(Json(rows.iter().map(row_to_run).collect()))
}

/// `GET /v1/runs/{id}`
pub async fn get(
    State(pool): State<PgPool>,
    auth: Principal,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Run>> {
    auth.require(Scope::Read)?;

    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;
    let row = sqlx::query(&format!(
        "SELECT {COLUMNS} FROM runs r JOIN workflows w
           ON w.org_id = r.org_id AND w.slug = r.workflow_slug
          WHERE r.id = $1"
    ))
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    tx.commit().await?;

    row.map(|r| Json(row_to_run(&r))).ok_or(ApiError::NotFound)
}

/// `POST /v1/runs/{id}/cancel`
///
/// Asks, rather than kills. The request writes `run.cancel_requested` and the
/// engine stops at its next checkpoint — a step boundary, so a run never dies
/// halfway through something. The event carries the actor, which is what makes
/// the intervention itself evidence (and the shape F-152 needs).
pub async fn cancel(
    State(pool): State<PgPool>,
    State(store): State<Arc<PayloadStore>>,
    auth: Principal,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Run>> {
    auth.require(Scope::Write)?;
    let org_id = auth.org_id();

    let mut tx = db::tenant_tx(&pool, &org_id.to_string()).await?;
    let current: Option<String> = sqlx::query_scalar("SELECT state::text FROM runs WHERE id = $1")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;

    let Some(state) = current else {
        return Err(ApiError::NotFound);
    };
    if matches!(state.as_str(), "completed" | "failed" | "cancelled") {
        return Err(ApiError::BadRequest(format!("this run already {state}")));
    }

    append(
        &mut tx,
        &store,
        org_id,
        NewEvent {
            run_id: id,
            event_type: "run.cancel_requested".into(),
            actor: auth.actor(),
            node: None,
            payload: serde_json::json!({}),
        },
    )
    .await?;
    tx.commit().await?;

    /* A run that has not started executing has no engine to notice, so the
    cancellation is applied here. One that is running stops at its next
    checkpoint and writes `run.cancelled` itself. */
    if state == "pending" {
        let mut tx = db::tenant_tx(&pool, &org_id.to_string()).await?;
        sqlx::query("UPDATE runs SET state = 'cancelled', ended_at = now() WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
    }

    get(State(pool), auth, Path(id)).await
}

/// `GET /v1/usage/slots` — how busy this organisation is, and how busy it may
/// be.
///
/// The numbers the header counter shows are the numbers the limiter enforces,
/// read from the same place, so "2/3 running" is never a different truth from
/// what the queue is doing.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Slots {
    pub running: i64,
    pub queued: i64,
    pub concurrency: i32,
    /// What one run may consume. The same numbers the engine enforces, so a
    /// customer reading this page and a customer reading a failed run's event
    /// are told the same thing.
    pub max_run_minutes: i32,
    pub max_step_payload_mb: i32,
    pub max_steps: i32,
}

pub async fn slots(State(pool): State<PgPool>, auth: Principal) -> ApiResult<Json<Slots>> {
    auth.require(Scope::Read)?;
    let org = auth.org_id();
    let (running, queued, concurrency) = queue::slots(&pool, org).await?;
    let limits = Limits::load(&pool, org).await?;

    Ok(Json(Slots {
        running,
        queued,
        concurrency,
        max_run_minutes: limits.max_run_minutes,
        max_step_payload_mb: limits.max_step_payload_mb,
        max_steps: limits.max_steps,
    }))
}

/// `GET /v1/workflows/{slug}/schedule` — the cron this workflow runs on, per
/// environment, and when it fires next.
///
/// The upcoming firings are computed by the parser that does the firing. A
/// screen that promised different times from the ones a customer gets would be
/// worse than a screen that promised nothing.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleOf {
    pub env: String,
    pub cron: String,
    pub enabled: bool,
    pub next_runs: Vec<DateTime<Utc>>,
    pub last_run_at: Option<DateTime<Utc>>,
}

pub async fn schedule_of(
    State(pool): State<PgPool>,
    auth: Principal,
    Path(slug): Path<String>,
) -> ApiResult<Json<Vec<ScheduleOf>>> {
    auth.require(Scope::Read)?;

    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;
    let rows = sqlx::query(
        "SELECT env_slug, cron, enabled, last_run_at
           FROM schedules WHERE workflow_slug = $1 ORDER BY env_slug",
    )
    .bind(&slug)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;

    Ok(Json(
        rows.into_iter()
            .map(|r| {
                let cron: String = r.get("cron");
                ScheduleOf {
                    env: r.get("env_slug"),
                    next_runs: schedule::upcoming(&cron, 3),
                    cron,
                    enabled: r.get("enabled"),
                    last_run_at: r.get("last_run_at"),
                }
            })
            .collect(),
    ))
}

/// The ticker: reconcile what the environments point at, then fire whatever is
/// due.
///
/// Started once per process. Several processes ticking is fine and expected —
/// a claim moves `next_at` before it hands a schedule over, so a firing belongs
/// to exactly one of them.
pub fn start_scheduler(pool: PgPool, store: Arc<PayloadStore>) {
    tokio::spawn(async move {
        let mut last_reconcile = std::time::Instant::now() - schedule::RECONCILE;

        loop {
            if last_reconcile.elapsed() >= schedule::RECONCILE {
                if let Err(e) = schedule::reconcile(&pool).await {
                    eprintln!("scheduler: reconciling: {e}");
                }
                /* Approvals nobody decided in time. On the same tick because it
                is the same kind of job — something the clock owes a run —
                and because a second loop would be a second thing to operate. */
                match crate::approvals::sweep_overdue(&pool).await {
                    Ok(0) => {}
                    Ok(n) => println!("scheduler: {n} approval(s) timed out"),
                    Err(e) => eprintln!("scheduler: sweeping approvals: {e}"),
                }
                last_reconcile = std::time::Instant::now();
            }

            match schedule::claim_due(&pool).await {
                Ok(Some(due)) => {
                    if let Err(e) = fire(&pool, &store, &due).await {
                        // The schedule has already moved on; this firing is
                        // lost and the next one is not affected.
                        eprintln!("scheduler: {}@{} did not start: {e}", due.workflow, due.env);
                    }
                }
                Ok(None) => tokio::time::sleep(schedule::TICK).await,
                Err(e) => {
                    eprintln!("scheduler: claiming: {e}");
                    tokio::time::sleep(schedule::TICK).await;
                }
            }
        }
    });
}

async fn fire(pool: &PgPool, store: &PayloadStore, due: &schedule::Due) -> ApiResult<Uuid> {
    let mut tx = db::tenant_tx(pool, &due.org_id.to_string()).await?;
    let id = start_run(
        &mut tx,
        store,
        Start {
            org_id: due.org_id,
            actor: "schedule",
            workflow: &due.workflow,
            env: &due.env,
            trigger: "cron",
            input: serde_json::json!({}),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(id)
}

/// Every state the schema knows, so a UI can build its filter without
/// hardcoding a list that will drift.
pub fn states() -> [&'static str; 6] {
    [
        RunState::Pending.as_str(),
        RunState::Running.as_str(),
        RunState::WaitingApproval.as_str(),
        RunState::Completed.as_str(),
        RunState::Failed.as_str(),
        RunState::Cancelled.as_str(),
    ]
}
