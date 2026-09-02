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
    /// The run this one replayed, if it is a replay.
    pub parent_run_id: Option<Uuid>,
    /// The parent seq it resumed from. Steps the parent completed before this
    /// were carried over; this step and everything after it ran again.
    pub resumed_from: Option<i64>,
    /// The policy this run ran under, pinned at creation. `None` when none was
    /// bound — the run shows exactly which rules governed it.
    pub policy_hash: Option<String>,
}

const COLUMNS: &str = "r.id, r.workflow_slug, w.name AS workflow_name, r.env_slug, r.def_hash,
     r.state::text AS state, r.trigger::text AS trigger, r.started_at, r.ended_at,
     r.duration_ms, r.steps, r.chain_ok, r.diverges_at, r.cost_usd::text AS cost_usd, r.tokens,
     r.parent_run_id, r.resumed_from, r.policy_hash";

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
        parent_run_id: r.get("parent_run_id"),
        resumed_from: r.get("resumed_from"),
        policy_hash: r.get("policy_hash"),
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

    /* Cassette mode: replay a recording instead of executing. `mode` is a word
    rather than a boolean so a future `mode` (dry-run, shadow) does not need a
    new field. Absent means an ordinary live run. */
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default, rename = "cassetteId")]
    pub cassette_id: Option<uuid::Uuid>,
    /// `fail` (the default) or `live` — what to do when the recording no longer
    /// matches. Ignored outside cassette mode.
    #[serde(default, rename = "driftPolicy")]
    pub drift_policy: Option<String>,

    /* Faults to inject, by node: `{ "score": "timeout" }`. A testing tool —
    the node produces the fault instead of executing, so the workflow's own
    error path is what gets exercised. Absent for an ordinary run. */
    #[serde(default)]
    pub faults: Option<std::collections::BTreeMap<String, String>>,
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
    /// `Some((body_hash, policy))` when this run replays a cassette.
    pub cassette: Option<(String, String)>,
    /// Faults to inject, by node, as JSON. `None` for an ordinary run.
    pub faults: Option<serde_json::Value>,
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
        cassette,
        faults,
    } = start;

    /* Refused before anything is written. A kill-switch that let runs be
    created and then cancelled them would fill the log with the evidence of its
    own race — and somebody watching the count would see it climbing. */
    if let Some((scope, reason)) = crate::command::stopped_by(tx, workflow, env).await? {
        return Err(ApiError::BadRequest(format!(
            "this {scope} is stopped: {reason}. Nothing starts until somebody releases it."
        )));
    }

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

    /* The plan, checked here and nowhere else. A run that has started is never
    stopped for a quota: being over a limit must not make work in flight
    disappear halfway through, which is the difference between a limit and an
    outage. */
    let standing = trazium_runtime::quota::standing_in(&mut *tx, org_id).await?;
    if standing.exhausted() {
        return Err(ApiError::QuotaExceeded(standing.refusal()));
    }

    /* Nobody should learn their limit from a refusal. The warning is an event
    in the organisation's chain, written once per threshold per month — so it
    is evidence rather than a side effect, and two requests crossing 80% at the
    same moment write one between them.

    Counted **including** this run: the standing above is what was true before
    it, and warning on that means the run that crosses a threshold is the one
    run that does not mention it. A customer would hear about 80% one run
    late, every time. */
    trazium_runtime::quota::warn_in(&mut *tx, store, org_id, standing.with_this_one()).await?;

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

    /* Cassette columns, set on the run so the worker reads one row and no
    join. A run with these is replayed; the engine loads the body by hash. */
    if let Some((body_hash, policy)) = &cassette {
        sqlx::query("UPDATE runs SET cassette_body_hash = $2, cassette_policy = $3 WHERE id = $1")
            .bind(id)
            .bind(body_hash)
            .bind(policy)
            .execute(&mut *tx)
            .await?;
    }
    if let Some(faults) = &faults {
        sqlx::query("UPDATE runs SET faults = $2 WHERE id = $1")
            .bind(id)
            .bind(faults)
            .execute(&mut *tx)
            .await?;
    }
    /* The policy bound to this workflow in this environment, pinned to the run
    like its definition. Resolved here so every origin — a person, a schedule, a
    webhook — is governed the same way, and a policy promoted a minute later
    does not change what this run ran under. */
    if let Some(policy_hash) = crate::policies::active_for(&mut *tx, workflow, env).await? {
        sqlx::query("UPDATE runs SET policy_hash = $2 WHERE id = $1")
            .bind(id)
            .bind(&policy_hash)
            .execute(&mut *tx)
            .await?;
    }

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

    /* Cassette mode replays a recording. The run is created with the input the
    cassette was cut with, not one the caller supplies — a replay against a
    different input is a different run, and the point of a cassette is to hold
    the input fixed while the definition changes underneath it. */
    let (cassette, run_input) = match input.mode.as_deref() {
        Some("cassette") => {
            let cassette_id = input
                .cassette_id
                .ok_or_else(|| ApiError::BadRequest("cassette mode needs a `cassetteId`".into()))?;
            let policy = input.drift_policy.as_deref().unwrap_or("fail");
            if !matches!(policy, "fail" | "live") {
                return Err(ApiError::BadRequest(
                    "`driftPolicy` is `fail` or `live`".into(),
                ));
            }
            let (body_hash, trigger) =
                crate::cassettes::for_run(&mut tx, &store, cassette_id).await?;
            (Some((body_hash, policy.to_string())), trigger)
        }
        Some(other) => {
            return Err(ApiError::BadRequest(format!("unknown run mode `{other}`")));
        }
        None => (None, input.input),
    };

    /* Faults are validated at the door: an unknown kind is a typo, and a typo
    in a test setup that silently does nothing is a test that passes for the
    wrong reason. */
    let faults = match &input.faults {
        Some(map) if !map.is_empty() => {
            for (node, kind) in map {
                if !matches!(kind.as_str(), "timeout" | "500" | "malformed") {
                    return Err(ApiError::BadRequest(format!(
                        "fault `{kind}` on `{node}` is not one of timeout, 500, malformed"
                    )));
                }
            }
            Some(serde_json::to_value(map).unwrap_or_default())
        }
        _ => None,
    };
    let is_test = cassette.is_some() || faults.is_some();

    let id = start_run(
        &mut tx,
        &store,
        Start {
            org_id,
            actor: &auth.actor(),
            workflow: &input.workflow,
            env: &input.env,
            trigger: if is_test { "cassette" } else { "manual" },
            input: run_input,
            cassette,
            faults,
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
    /// The replays of one run — what a run detail asks to show its attempts.
    pub parent: Option<Uuid>,
    /// Free text over the run id and the workflow's name. Answered here rather
    /// than in the caller: a browser filtering the page it was given finds
    /// nothing on the run somebody is looking for as soon as the history is
    /// longer than a page, and reports it as "no results".
    pub q: Option<String>,
    /// Half-open window over `startedAt`, either end optional.
    pub from: Option<DateTime<Utc>>,
    pub to: Option<DateTime<Utc>>,
    /// Narrow to one project, by slug.
    pub project: Option<String>,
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
            AND ($4::uuid IS NULL OR r.parent_run_id = $4)
            /* `position`, not `ILIKE`: a search for `%` is a search for a
            per-cent sign, and with `ILIKE` it would silently be a wildcard
            matching every run in the organisation. */
            AND ($5::text IS NULL
                 OR position(lower($5) in lower(r.id::text)) > 0
                 OR position(lower($5) in lower(w.name)) > 0)
            AND ($6::timestamptz IS NULL OR r.started_at >= $6)
            AND ($7::timestamptz IS NULL OR r.started_at < $7)
            AND ($8::text IS NULL
                 OR w.project_id = (SELECT id FROM projects WHERE slug = $8))
          ORDER BY r.started_at DESC
          LIMIT $9"
    ))
    .bind(query.workflow.filter(|w| w != "all"))
    .bind(query.env.filter(|e| e != "all"))
    .bind(query.state.filter(|s| s != "all"))
    .bind(query.parent)
    .bind(
        query
            .q
            .map(|q| q.trim().to_string())
            .filter(|q| !q.is_empty()),
    )
    .bind(query.from)
    .bind(query.to)
    .bind(query.project)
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

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Replay {
    /// A seq in the parent's chain. Steps the parent completed strictly before
    /// it are carried over; the step it belongs to, and everything after, runs
    /// again.
    pub from_seq: i64,
}

/// `POST /v1/runs/{id}/replay`
///
/// A replay is a new run, not an edit of the old one. The failure stays in the
/// log exactly as it happened — a system that lets somebody rewrite a run into
/// a success is the thing this product exists to make impossible — and the
/// second attempt is its own chain that names its parent.
///
/// What it does not re-execute, it carries: each step the parent completed
/// before `fromSeq` is appended to the child's chain as its own
/// `step.completed`, carrying `replayed_from {run, seq}`. So the child's log
/// answers "what actually ran this time?" and that pointer answers "where did
/// the rest come from?" — both walkable by `verify`, neither taking the API's
/// word for it.
///
/// The definition is the parent's, by hash. Replaying against whatever is
/// promoted now would be a different execution wearing the same run's clothes,
/// and the question a replay answers is "would this have worked?".
pub async fn replay(
    State(pool): State<PgPool>,
    State(store): State<Arc<PayloadStore>>,
    auth: Principal,
    Path(id): Path<Uuid>,
    Json(input): Json<Replay>,
) -> ApiResult<(StatusCode, Json<Run>)> {
    auth.require(Scope::Write)?;
    let org_id = auth.org_id();

    if input.from_seq < 1 {
        return Err(ApiError::BadRequest(
            "`fromSeq` is a position in the run's chain, which starts at 1".into(),
        ));
    }

    let mut tx = db::tenant_tx(&pool, &org_id.to_string()).await?;
    let parent = sqlx::query(
        "SELECT workflow_slug, env_slug, def_hash, state::text AS state FROM runs WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;

    let Some(parent) = parent else {
        return Err(ApiError::NotFound);
    };
    let state: String = parent.get("state");

    /* A run still going has a log that is still growing, so "the steps before
    seq N" is a moving answer. Cancel it first, or wait for it. */
    if !matches!(state.as_str(), "completed" | "failed" | "cancelled") {
        return Err(ApiError::BadRequest(format!(
            "this run is still {state} — a replay resumes from a chain that has stopped changing"
        )));
    }

    let (workflow, env, def_hash): (String, String, String) = (
        parent.get("workflow_slug"),
        parent.get("env_slug"),
        parent.get("def_hash"),
    );

    let child: Uuid = sqlx::query_scalar(
        "INSERT INTO runs (org_id, workflow_slug, env_slug, def_hash, state, trigger,
                           parent_run_id, resumed_from)
         VALUES ($1, $2, $3, $4, 'pending', 'manual', $5, $6)
         RETURNING id",
    )
    .bind(org_id)
    .bind(&workflow)
    .bind(&env)
    .bind(&def_hash)
    .bind(id)
    .bind(input.from_seq)
    .fetch_one(&mut *tx)
    .await?;

    let run = engine::Run {
        id: child,
        org_id,
        actor: auth.actor(),
        env: env.clone(),
    };
    let parent_run = engine::Run {
        id,
        org_id,
        actor: auth.actor(),
        env,
    };

    /* The same input the parent was given. A replay with a different input
    would answer a question nobody asked. */
    let started = engine::input_of(&pool, &store, &parent_run).await?;
    engine::start(
        &mut tx,
        &store,
        &run,
        serde_json::json!({
            "input": started,
            "trigger": "replay",
            "parent_run": id,
            "resumed_from": input.from_seq,
        }),
    )
    .await?;

    /* Carried over, one event each, in the order the parent completed them.
    The engine reads these back exactly as it reads a resumed run's own steps
    — that is why a replay needs no special case in the executor. */
    for step in engine::reusable_steps(&pool, &store, &parent_run, input.from_seq).await? {
        let mut payload = step.payload;
        if let Some(object) = payload.as_object_mut() {
            object.insert(
                "replayed_from".into(),
                serde_json::json!({ "run": id, "seq": step.seq }),
            );
        }
        append(
            &mut tx,
            &store,
            org_id,
            NewEvent {
                run_id: child,
                event_type: "step.completed".into(),
                /* The actor is whoever asked for the replay, not whoever ran
                the original: this event is their claim that the earlier result
                stands, and `replayed_from` is where it can be checked. */
                actor: auth.actor(),
                node: Some(step.node),
                payload,
            },
        )
        .await?;
    }

    queue::enqueue(&mut tx, org_id, child).await?;

    let row = sqlx::query(&format!(
        "SELECT {COLUMNS} FROM runs r JOIN workflows w
           ON w.org_id = r.org_id AND w.slug = r.workflow_slug
          WHERE r.id = $1"
    ))
    .bind(child)
    .fetch_one(&mut *tx)
    .await?;
    let created = row_to_run(&row);
    tx.commit().await?;

    Ok((StatusCode::ACCEPTED, Json(created)))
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
    body: Option<Json<Intervention>>,
) -> ApiResult<Json<Run>> {
    let org_id = auth.org_id();
    let run = intervene(
        pool.clone(),
        store,
        auth.clone(),
        id,
        "run.cancel_requested",
        body,
    )
    .await?;

    /* A run that has not started executing has no engine to notice, so the
    cancellation is applied here. One that is running stops at its next
    checkpoint and writes `run.cancelled` itself. A paused one has no engine
    either — it is nobody's turn — so it ends here as well. */
    if matches!(run.state.as_str(), "pending" | "paused") {
        let mut tx = db::tenant_tx(&pool, &org_id.to_string()).await?;
        sqlx::query("UPDATE runs SET state = 'cancelled', ended_at = now() WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;

        /* Read back rather than returned from before the update. A caller
        told `pending` by the same call that ended the run would have to poll
        to learn what it already knows. */
        return get(State(pool), auth, Path(id)).await;
    }
    Ok(run)
}

/// A word from the person who intervened.
#[derive(serde::Deserialize, Default)]
pub struct Intervention {
    /// Required for a pause or a stop, and not for politeness.
    ///
    /// An intervention is evidence. "Somebody stopped this run in March" is
    /// not an answer anybody can act on a year later, and the person who knows
    /// why is the person pressing the button.
    #[serde(default)]
    pub reason: String,
}

/// `POST /v1/runs/{id}/pause`
///
/// Asks, like cancel. The request writes `run.pause_requested` and the engine
/// stops at its next checkpoint — between steps, and for an agent also between
/// iterations, because one step can be twenty model calls and a person who
/// pressed stop should not wait for the whole loop.
pub async fn pause(
    State(pool): State<PgPool>,
    State(store): State<Arc<PayloadStore>>,
    auth: Principal,
    Path(id): Path<Uuid>,
    body: Option<Json<Intervention>>,
) -> ApiResult<Json<Run>> {
    intervene(pool, store, auth, id, "run.pause_requested", body).await
}

/// `POST /v1/runs/{id}/resume`
///
/// A resume does not delete the pause; it supersedes it. Both stay in the
/// chain, so "who stopped this, and who let it go again" is a question the log
/// answers rather than one that depends on somebody remembering.
pub async fn resume(
    State(pool): State<PgPool>,
    State(store): State<Arc<PayloadStore>>,
    auth: Principal,
    Path(id): Path<Uuid>,
    body: Option<Json<Intervention>>,
) -> ApiResult<Json<Run>> {
    intervene(pool, store, auth, id, "run.resume_requested", body).await
}

/// The one path for pause, resume and stop.
///
/// They differ in the event they write and in which states they make sense
/// from; everything else — the tenant transaction, the actor, requeueing a run
/// nobody is executing — is the same, and three copies of it would be three
/// places for the actor to go missing from.
async fn intervene(
    pool: PgPool,
    store: Arc<PayloadStore>,
    auth: Principal,
    id: Uuid,
    event_type: &str,
    body: Option<Json<Intervention>>,
) -> ApiResult<Json<Run>> {
    auth.require(Scope::Write)?;
    let org_id = auth.org_id();
    let reason = body.map(|Json(b)| b.reason).unwrap_or_default();

    let resuming = event_type == "run.resume_requested";
    if !resuming && reason.trim().is_empty() {
        return Err(ApiError::BadRequest(
            "stopping a run needs a reason: the intervention is evidence, and the person \
             pressing the button is the one who knows why"
                .into(),
        ));
    }

    let mut tx = db::tenant_tx(&pool, &org_id.to_string()).await?;
    let current: Option<String> = sqlx::query_scalar("SELECT state::text FROM runs WHERE id = $1")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
    let Some(state) = current else {
        return Err(ApiError::NotFound);
    };

    /* A run that has ended cannot be intervened in, and saying so is better
    than accepting the request and doing nothing — a stop that silently did
    nothing is how somebody believes a run was stopped. */
    if matches!(state.as_str(), "completed" | "failed" | "cancelled") {
        return Err(ApiError::BadRequest(format!("this run already {state}")));
    }
    if resuming && state != "paused" {
        return Err(ApiError::BadRequest(format!(
            "this run is {state}, not paused — there is nothing to resume"
        )));
    }
    if state == "paused" && event_type == "run.pause_requested" {
        return Err(ApiError::BadRequest("this run is already paused".into()));
    }

    append(
        &mut tx,
        &store,
        org_id,
        NewEvent {
            run_id: id,
            event_type: event_type.into(),
            actor: auth.actor(),
            node: None,
            payload: serde_json::json!({ "reason": reason }),
        },
    )
    .await?;

    if resuming {
        /* Back into the queue, and back to `pending` so a worker will claim
        it. The steps it already completed are in the log and are not repeated;
        an agent that was mid-loop restores its conversation from the pause. */
        sqlx::query("UPDATE runs SET state = 'pending' WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        trazium_runtime::queue::enqueue(&mut tx, org_id, id).await?;
    }
    tx.commit().await?;

    /* A run nobody is executing has no engine to notice, so the pause is
    applied here. One that is running stops at its next checkpoint and writes
    `run.paused` itself.

    Only for a pause: cancelling a pending run ends it, which is `cancel`'s
    own business below. Sharing this branch made a stop briefly park the run
    instead. */
    if event_type == "run.pause_requested" && state == "pending" {
        let mut tx = db::tenant_tx(&pool, &org_id.to_string()).await?;
        sqlx::query("UPDATE runs SET state = 'paused' WHERE id = $1")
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

/// One entry of the organisation's timetable.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Schedule {
    pub id: Uuid,
    pub workflow: String,
    pub workflow_name: String,
    pub env: String,
    pub cron: String,
    pub timezone: String,
    pub enabled: bool,
    pub last_run_at: Option<DateTime<Utc>>,
    pub next_run_at: DateTime<Utc>,
    pub created_by: String,
}

/// `GET /v1/schedules` — every cron entry in the organisation.
///
/// These rows are not authored. They are reconciled from what each environment
/// points at: a workflow whose promoted definition has a `trigger.cron` node
/// has a schedule, and one whose definition loses it stops having one within
/// the minute. Timing is part of the version, which is why promoting a
/// definition promotes its timing too — and why there is no endpoint here that
/// creates one.
pub async fn schedules(
    State(pool): State<PgPool>,
    auth: Principal,
    Query(query): Query<crate::usage::ScopeQuery>,
) -> ApiResult<Json<Vec<Schedule>>> {
    auth.require(Scope::Read)?;

    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;
    let rows = sqlx::query(
        "SELECT s.id, s.workflow_slug, w.name AS workflow_name, s.env_slug, s.cron,
                s.timezone, s.enabled, s.last_run_at, s.next_run_at, s.created_by
           FROM schedules s
           JOIN workflows w ON w.org_id = s.org_id AND w.slug = s.workflow_slug
          WHERE $1::text IS NULL
             OR w.project_id = (SELECT id FROM projects WHERE slug = $1)
          ORDER BY s.next_run_at",
    )
    .bind(&query.project)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;

    Ok(Json(
        rows.iter()
            .map(|r| Schedule {
                id: r.get("id"),
                workflow: r.get("workflow_slug"),
                workflow_name: r.get("workflow_name"),
                env: r.get("env_slug"),
                cron: r.get("cron"),
                timezone: r.get("timezone"),
                enabled: r.get("enabled"),
                last_run_at: r.get("last_run_at"),
                next_run_at: r.get("next_run_at"),
                created_by: r.get("created_by"),
            })
            .collect(),
    ))
}

#[derive(Debug, Deserialize)]
pub struct Enablement {
    pub enabled: bool,
}

/// `PATCH /v1/schedules/{id}` — pause a timetable entry, or let it run again.
///
/// The one thing about a schedule that is operational rather than versioned.
/// Reconciling leaves it alone, so a schedule paused at 3am stays paused
/// through the next deploy — which is the point: the person who paused it did
/// not mean "until somebody promotes something".
///
/// Scoped `deploy`, because silencing a timetable changes what production does.
pub async fn set_schedule_enabled(
    State(pool): State<PgPool>,
    auth: Principal,
    Path(id): Path<Uuid>,
    Json(input): Json<Enablement>,
) -> ApiResult<StatusCode> {
    auth.require(Scope::Deploy)?;

    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;
    let changed = sqlx::query("UPDATE schedules SET enabled = $2 WHERE id = $1")
        .bind(id)
        .bind(input.enabled)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    tx.commit().await?;

    if changed == 0 {
        return Err(ApiError::NotFound);
    }
    Ok(StatusCode::NO_CONTENT)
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
        let mut last_alert = std::time::Instant::now() - trazium_runtime::alerts::TICK;

        loop {
            if last_reconcile.elapsed() >= schedule::RECONCILE {
                if let Err(e) = schedule::reconcile(&pool).await {
                    tracing::warn!("scheduler: reconciling: {e}");
                }
                /* Approvals nobody decided in time. On the same tick because it
                is the same kind of job — something the clock owes a run —
                and because a second loop would be a second thing to operate. */
                match crate::approvals::sweep_overdue(&pool).await {
                    Ok(0) => {}
                    Ok(n) => tracing::info!("scheduler: {n} approval(s) timed out"),
                    Err(e) => tracing::warn!("scheduler: sweeping approvals: {e}"),
                }
                last_reconcile = std::time::Instant::now();
            }

            /* The alerter, on its own interval and on this same loop. Standing
            questions about the ledger are the third thing the clock owes
            somebody, and a third loop would be a third thing to operate. */
            if last_alert.elapsed() >= trazium_runtime::alerts::TICK {
                match trazium_runtime::alerts::sweep(&pool, &store).await {
                    Ok(0) => {}
                    Ok(n) => tracing::info!("scheduler: {n} alert(s) fired"),
                    Err(e) => tracing::warn!("scheduler: sweeping alerts: {e}"),
                }
                last_alert = std::time::Instant::now();
            }

            match schedule::claim_due(&pool).await {
                Ok(Some(due)) => {
                    if let Err(e) = fire(&pool, &store, &due).await {
                        // The schedule has already moved on; this firing is
                        // lost and the next one is not affected.
                        tracing::warn!(
                            "scheduler: {}@{} did not start: {e}",
                            due.workflow,
                            due.env
                        );
                    }
                }
                Ok(None) => tokio::time::sleep(schedule::TICK).await,
                Err(e) => {
                    tracing::warn!("scheduler: claiming: {e}");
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
            cassette: None,
            faults: None,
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
