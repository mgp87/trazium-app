//! What the engine promises, against a real Postgres.
//!
//!   1. a five-node workflow with a branch runs, end to end, and takes the
//!      edge its value names;
//!   2. a run that was interrupted continues from the first step that never
//!      completed — nothing is replayed, so nothing happens twice;
//!   3. a run records the version it executed, not the pointer it followed;
//!   4. cancellation is cooperative and carries the actor who asked;
//!   5. the chain a run leaves behind verifies.
//!
//! The "interrupted" case is the one worth reading. It does not kill a
//! process — it starts a run against a definition whose third node this build
//! cannot execute, which leaves the run failed with two steps done, then
//! executes the same run again against a definition it *can* finish. That is
//! the same situation a `kill -9` produces (a chain that stops mid-run) without
//! a test that has to fork.

use std::sync::Arc;

use api::auth::{AppState, RateLimiter, mint};
use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode},
};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use trazium_core::{def::Definition, payload::PayloadStore};
use trazium_runtime::engine::{self, State};
use uuid::Uuid;

const TEST_DB: &str = "trazium_runs_test";

/// Five nodes and a branch, which is what the DoD asks for.
const SCREENING: &str = r#"
version: 1
name: screening
nodes:
  - id: inbound
    type: trigger.webhook
    config: { path: /hooks/screening }
  - id: route
    type: logic.branch
    config: { on: decision }
  - id: advance
    type: validate.assert
    config: { path: decision, equals: advance }
  - id: hold
    type: logic.merge
  - id: recorded
    type: logic.merge
edges:
  - { from: inbound, to: route }
  - { from: route, to: advance, when: advance }
  - { from: route, to: hold }
  - { from: advance, to: recorded }
  - { from: hold, to: recorded }
"#;

#[tokio::test]
async fn a_workflow_runs_resumes_and_stops_when_asked() {
    let Ok(admin_url) = std::env::var("TEST_DATABASE_URL") else {
        eprintln!("TEST_DATABASE_URL unset — skipping the database tests");
        return;
    };

    let (authority, _) = admin_url.rsplit_once('/').expect("url with a database");
    let host = authority
        .rsplit_once('@')
        .map(|(_, h)| h)
        .unwrap_or_else(|| authority.trim_start_matches("postgres://"));
    let owner_url = format!("{authority}/{TEST_DB}");
    let app_url = format!("postgres://trazium_app:trazium_app@{host}/{TEST_DB}");

    let admin = PgPool::connect(&admin_url).await.expect("connect admin");
    sqlx::query(&format!("DROP DATABASE IF EXISTS {TEST_DB} WITH (FORCE)"))
        .execute(&admin)
        .await
        .expect("drop");
    sqlx::query(&format!("CREATE DATABASE {TEST_DB}"))
        .execute(&admin)
        .await
        .expect("create");
    admin.close().await;
    api::db::migrate(&owner_url).await.expect("migrations");

    let owner = PgPool::connect(&owner_url).await.expect("connect owner");
    let org: Uuid =
        sqlx::query_scalar("INSERT INTO orgs (name, slug) VALUES ('Acme','runs-a') RETURNING id")
            .fetch_one(&owner)
            .await
            .expect("org");
    sqlx::query(
        "INSERT INTO workflows (org_id, slug, name, created_by, updated_by)
         VALUES ($1, 'screening', 'Screening', 'test', 'test')",
    )
    .bind(org)
    .execute(&owner)
    .await
    .expect("workflow");
    let key = seed_key(&owner, org, &["read", "write", "deploy"]).await;

    let store = Arc::new(PayloadStore::Fs(trazium_core::payload::FsStore::new(
        std::env::temp_dir().join(format!("trazium-runs-{}", Uuid::new_v4())),
    )));
    let pool = api::db::connect(&app_url);
    let app = router(&pool, store.clone());

    /* The workers, as `main` starts them. Two, so the test is exercising a
    claim that several of them compete for rather than a queue with one
    reader. */
    trazium_runtime::queue::start(&pool, &store, 2);

    // ---------------------------------------------- push it and make it live
    let (status, body) = call(&app, "POST", "/v1/definitions", &key, Some(SCREENING)).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let def_hash = body["defHash"].as_str().expect("hash").to_string();

    let (status, _) = call(
        &app,
        "PUT",
        "/v1/workflows/screening/refs/prod",
        &key,
        Some(&json!({ "defHash": def_hash }).to_string()),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // ------------------------------------------------------- 1. it runs
    let (status, body) = call(
        &app,
        "POST",
        "/v1/runs",
        &key,
        Some(&json!({ "workflow": "screening", "input": { "decision": "advance" } }).to_string()),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    let run_id = body["id"].as_str().expect("a run id").to_string();
    assert_eq!(
        body["defHash"], def_hash,
        "a run pins the version it executes, not the pointer it followed"
    );

    let run = settle(&app, &key, &run_id).await;
    assert_eq!(run["state"], "completed", "{run}");
    assert_eq!(
        run["steps"], 4,
        "trigger, branch, assert, merge — hold is not on this path"
    );
    assert!(
        run["durationMs"].as_i64().is_some(),
        "a finished run has a duration"
    );

    // The path it took is in the log, not in a status field.
    let events = events_of(&app, &key, &run_id).await;
    let visited: Vec<&str> = events
        .iter()
        .filter(|e| e["type"] == "step.completed")
        .filter_map(|e| e["node"].as_str())
        .collect();
    assert_eq!(
        visited,
        vec!["inbound", "route", "advance", "recorded"],
        "the branch took the edge its value named, and `hold` was never entered"
    );

    // ------------------------------------------- the other side of the branch
    let (_, body) = call(
        &app,
        "POST",
        "/v1/runs",
        &key,
        Some(&json!({ "workflow": "screening", "input": { "decision": "reject" } }).to_string()),
    )
    .await;
    let rejected = settle(&app, &key, body["id"].as_str().expect("id")).await;
    assert_eq!(rejected["state"], "completed");
    let events = events_of(&app, &key, rejected["id"].as_str().unwrap()).await;
    let visited: Vec<&str> = events
        .iter()
        .filter(|e| e["type"] == "step.completed")
        .filter_map(|e| e["node"].as_str())
        .collect();
    assert_eq!(
        visited,
        vec!["inbound", "route", "hold", "recorded"],
        "an unlabelled edge is the default, so a branch is total"
    );

    // --------------------------------------------------- 2. a run that stopped
    /* A definition whose third node this build cannot execute: the run fails
    with two steps done, which is the state a `kill -9` leaves behind. */
    let interrupted = Definition::parse(&SCREENING.replace(
        "  - id: advance\n    type: validate.assert\n    config: { path: decision, equals: advance }",
        "  - id: advance\n    type: connection.http\n    config: { url: 'https://example.test' }",
    ))
    .expect("valid");

    let stopped = start_run(&owner, org, &def_hash).await;
    let run = engine::Run {
        id: stopped,
        org_id: org,
        actor: "test".into(),
        env: "prod".into(),
    };

    /* Deliberately over the 32 KiB inline threshold, so every step's payload
    goes to the payload store and the row keeps only its hash. A resumed run
    has to read those back from the store — a reader that only looks at the
    column sees `null` for exactly the payloads big enough to matter, and
    continues with nothing. */
    let input = json!({ "decision": "advance", "transcript": "x".repeat(64 * 1024) });
    engine::start(
        &mut api::db::tenant_tx(&pool, &org.to_string())
            .await
            .expect("tx"),
        &store,
        &run,
        input.clone(),
    )
    .await
    .expect("recorded");

    let outcome = engine::execute(&pool, &store, &run, &interrupted, input.clone())
        .await
        .expect("the engine reports rather than panics");
    assert_eq!(
        outcome,
        State::Failed,
        "a node this build cannot run fails it"
    );

    let before: Vec<String> = completed(&owner, stopped).await;
    assert_eq!(before, vec!["inbound", "route"], "two steps got done");

    /* Now the same run, against the definition that can finish. The two steps
    that completed are not repeated — the engine reads their outputs from the
    chain — and the run finishes. */
    let outcome = engine::execute(
        &pool,
        &store,
        &run,
        &Definition::parse(SCREENING).expect("valid"),
        input,
    )
    .await
    .expect("resumed");
    assert_eq!(outcome, State::Completed);

    let after = completed(&owner, stopped).await;
    assert_eq!(
        after,
        vec!["inbound", "route", "advance", "recorded"],
        "it continued rather than starting over"
    );
    let started: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM events
          WHERE run_id = $1 AND event_type = 'step.started' AND node IN ('inbound','route')",
    )
    .bind(stopped)
    .fetch_one(&owner)
    .await
    .expect("count");
    assert_eq!(
        started, 2,
        "the steps that had already completed were not started a second time"
    );

    // ----------------------------------------------------- 4. cancellation
    let waiting = start_run(&owner, org, &def_hash).await;
    /* A reason is required. An intervention nobody explained is not evidence
    a year later, and the person pressing the button is the one who knows. */
    let (refused, _) = call(
        &app,
        "POST",
        &format!("/v1/runs/{waiting}/cancel"),
        &key,
        Some(r#"{"reason":"  "}"#),
    )
    .await;
    assert_eq!(
        refused,
        StatusCode::BAD_REQUEST,
        "a blank reason is no reason"
    );

    let (status, body) = call(
        &app,
        "POST",
        &format!("/v1/runs/{waiting}/cancel"),
        &key,
        Some(r#"{"reason":"started against the wrong environment"}"#),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["state"], "cancelled",
        "a run that never started stops at once"
    );

    let asked: Vec<(String, String)> =
        sqlx::query_as("SELECT event_type, actor FROM events WHERE run_id = $1 ORDER BY seq")
            .bind(waiting)
            .fetch_all(&owner)
            .await
            .expect("events");
    assert_eq!(asked[0].0, "run.cancel_requested");
    assert!(
        asked[0].1.starts_with("token:"),
        "the intervention names who asked: {:?}",
        asked[0]
    );

    /* A run already asked to stop does not start executing when the engine
    picks it up — the check is between steps, and the first one counts. */
    let run = engine::Run {
        id: waiting,
        org_id: org,
        actor: "test".into(),
        env: "prod".into(),
    };
    let outcome = engine::execute(
        &pool,
        &store,
        &run,
        &Definition::parse(SCREENING).expect("valid"),
        json!({}),
    )
    .await
    .expect("executed");
    assert_eq!(outcome, State::Cancelled);
    assert!(
        completed(&owner, waiting).await.is_empty(),
        "nothing ran after the cancellation was asked for"
    );

    let (status, body) = call(
        &app,
        "POST",
        &format!("/v1/runs/{waiting}/cancel"),
        &key,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "cancelling twice: {body}");

    // ------------------------------------------------ 5. the chain verifies
    let (status, verified) = call(
        &app,
        "POST",
        &format!("/v1/runs/{run_id}/verify"),
        &key,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(verified["exitCode"], 0, "{verified}");

    // ------------------------------------------------------- the list
    let (status, body) = call(&app, "GET", "/v1/runs?limit=50", &key, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_array().map(|a| a.len()), Some(4), "{body}");
    assert_eq!(
        body[0]["workflowName"], "Screening",
        "the list carries the name a person reads"
    );

    let (_, body) = call(&app, "GET", "/v1/runs?state=cancelled", &key, None).await;
    assert_eq!(body.as_array().map(|a| a.len()), Some(1), "filters apply");

    let (status, _) = call(
        &app,
        "GET",
        &format!("/v1/runs/{}", Uuid::new_v4()),
        &key,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // A workflow with nothing promoted says so rather than 500ing.
    sqlx::query(
        "INSERT INTO workflows (org_id, slug, name, created_by, updated_by)
         VALUES ($1, 'empty', 'Empty', 'test', 'test')",
    )
    .bind(org)
    .execute(&owner)
    .await
    .expect("workflow");
    let (status, body) = call(
        &app,
        "POST",
        "/v1/runs",
        &key,
        Some(&json!({ "workflow": "empty" }).to_string()),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        body["message"]
            .as_str()
            .unwrap_or_default()
            .contains("promote"),
        "{body}"
    );

    owner.close().await;
}

/// Poll until the run stops moving. The API returns as soon as the run exists,
/// so a test that reads immediately reads `pending` — which is true, and not
/// what it wants to assert.
async fn settle(app: &Router, key: &str, id: &str) -> Value {
    for _ in 0..100 {
        let (_, body) = call(app, "GET", &format!("/v1/runs/{id}"), key, None).await;
        if matches!(
            body["state"].as_str(),
            Some("completed" | "failed" | "cancelled")
        ) {
            return body;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("run {id} never finished");
}

async fn events_of(app: &Router, key: &str, id: &str) -> Vec<Value> {
    let (_, body) = call(
        app,
        "GET",
        &format!("/v1/runs/{id}/events?limit=500"),
        key,
        None,
    )
    .await;
    body["events"].as_array().cloned().unwrap_or_default()
}

async fn completed(owner: &PgPool, run: Uuid) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT node FROM events
          WHERE run_id = $1 AND event_type = 'step.completed' ORDER BY seq",
    )
    .bind(run)
    .fetch_all(owner)
    .await
    .expect("completed steps")
}

/// A run row without going through the API, for the cases that drive the
/// engine directly.
async fn start_run(owner: &PgPool, org: Uuid, def_hash: &str) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO runs (org_id, workflow_slug, env_slug, def_hash, state, trigger)
         VALUES ($1, 'screening', 'prod', $2, 'pending', 'manual') RETURNING id",
    )
    .bind(org)
    .bind(def_hash)
    .fetch_one(owner)
    .await
    .expect("run")
}

fn router(pool: &PgPool, payloads: Arc<PayloadStore>) -> Router {
    api::router(AppState {
        metrics: Arc::new(api::observe::Metrics::default()),
        pool: pool.clone(),
        limits: Arc::new(RateLimiter::per_minute(100_000)),
        // No throttle in tests: they are one caller by definition.
        sources: Arc::new(RateLimiter::per_minute(1_000_000)),
        payloads,
        workos: api::workos::Workos::from_env(),
    })
}

async fn call(
    app: &Router,
    method: &str,
    uri: &str,
    token: &str,
    body: Option<&str>,
) -> (StatusCode, Value) {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", format!("Bearer {token}"));
    let req = match body {
        // A definition arrives as YAML and everything else as JSON, which is
        // exactly how a customer's own client would send them.
        Some(b) => req
            .header(
                "content-type",
                if b.trim_start().starts_with('{') {
                    "application/json"
                } else {
                    "application/yaml"
                },
            )
            .body(Body::from(b.to_string())),
        None => req.body(Body::empty()),
    }
    .expect("request");

    let res = app.clone().oneshot(req).await.expect("response");
    let status = res.status();
    let bytes = axum::body::to_bytes(res.into_body(), 1 << 22)
        .await
        .expect("body");
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn seed_key(owner: &PgPool, org: Uuid, scopes: &[&str]) -> String {
    let minted = mint("api");
    sqlx::query(
        "INSERT INTO api_tokens (org_id, name, prefix, token_hash, scopes, created_by)
         VALUES ($1, 'test', $2, $3, $4::text[]::token_scope[], 'test')",
    )
    .bind(org)
    .bind(&minted.prefix)
    .bind(&minted.hash)
    .bind(scopes)
    .execute(owner)
    .await
    .expect("insert token");
    minted.secret
}
