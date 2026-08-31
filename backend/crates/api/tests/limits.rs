//! No single run consumes pathological resources.
//!
//! Three limits, three tests, each triggered rather than reasoned about, and
//! each asserting the same two things: the run fails cleanly — the state any
//! other failure ends in, not a crash — and the event says which limit, what
//! the run did, and what it was allowed. "Limit exceeded" alone tells a
//! customer nothing they can act on.
//!
//! The limits are per tenant, so each case is a row rather than a rebuild.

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
use trazium_core::payload::PayloadStore;
use uuid::Uuid;

const TEST_DB: &str = "trazium_limits_test";

/// Four steps, so a ceiling of two is something to hit.
const FOUR_STEPS: &str = r#"
version: 1
name: four
nodes:
  - id: start
    type: trigger.manual
  - id: a
    type: logic.merge
  - id: b
    type: logic.merge
  - id: c
    type: logic.merge
edges:
  - { from: start, to: a }
  - { from: a, to: b }
  - { from: b, to: c }
"#;

#[tokio::test]
async fn every_limit_stops_a_run_and_says_why() {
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
        sqlx::query_scalar("INSERT INTO orgs (name, slug) VALUES ('Acme','limits') RETURNING id")
            .fetch_one(&owner)
            .await
            .expect("org");
    sqlx::query(
        "INSERT INTO workflows (org_id, slug, name, created_by, updated_by)
         VALUES ($1, 'four', 'Four', 'test', 'test')",
    )
    .bind(org)
    .execute(&owner)
    .await
    .expect("workflow");
    let key = seed_key(&owner, org, &["read", "write", "deploy"]).await;

    let store = Arc::new(PayloadStore::Fs(trazium_core::payload::FsStore::new(
        std::env::temp_dir().join(format!("trazium-limits-{}", Uuid::new_v4())),
    )));
    let pool = api::db::connect(&app_url);
    let app = router(&pool, store.clone());
    trazium_runtime::queue::start(&pool, &store, 2);

    let (status, body) = call(&app, "POST", "/v1/definitions", &key, Some(FOUR_STEPS)).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let hash = body["defHash"].as_str().expect("hash").to_string();
    let (status, _) = call(
        &app,
        "PUT",
        "/v1/workflows/four/refs/prod",
        &key,
        Some(&json!({ "defHash": hash }).to_string()),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // -------------------------------------------------- with room to breathe
    set_limits(&owner, org, 30, 10, 500).await;
    let run = run_and_settle(&app, &key, json!({})).await;
    assert_eq!(run["state"], "completed", "nothing is limited yet: {run}");
    assert_eq!(run["steps"], 4);

    // ------------------------------------------------------------- steps
    set_limits(&owner, org, 30, 10, 2).await;
    let run = run_and_settle(&app, &key, json!({})).await;
    assert_eq!(run["state"], "failed", "{run}");
    let why = failure(&app, &key, run["id"].as_str().unwrap()).await;
    assert_eq!(why["error"], "limit_exceeded");
    assert_eq!(why["limit"], "max_steps");
    assert!(
        why["detail"]
            .as_str()
            .unwrap_or_default()
            .contains("the limit is 2"),
        "the event says what was allowed: {why}"
    );
    assert!(
        why["docs"].as_str().unwrap_or_default().contains("limits"),
        "and where to read about it: {why}"
    );
    assert_eq!(
        run["steps"], 2,
        "it stopped at the ceiling rather than after it"
    );

    // -------------------------------------------------------------- time
    /* A limit of zero minutes: every run is already over it, which triggers the
    check without a test that waits half an hour to prove a comparison. */
    set_limits(&owner, org, 0, 10, 500).await;
    let run = run_and_settle(&app, &key, json!({})).await;
    assert_eq!(run["state"], "failed", "{run}");
    let why = failure(&app, &key, run["id"].as_str().unwrap()).await;
    assert_eq!(why["limit"], "max_run_minutes");
    assert_eq!(
        run["steps"], 0,
        "stopped at the first boundary, before any work"
    );

    // ----------------------------------------------------------- payload
    /* One megabyte allowed, and an input a little over it. The trigger hands
    its input on as its output, so the first step is where it is caught —
    before the oversized payload reaches the log, which is the storage the
    limit exists to bound. */
    set_limits(&owner, org, 30, 1, 500).await;
    let big = json!({ "transcript": "x".repeat(1024 * 1024 + 512) });
    let run = run_and_settle(&app, &key, big).await;
    assert_eq!(run["state"], "failed", "{run}");
    let why = failure(&app, &key, run["id"].as_str().unwrap()).await;
    assert_eq!(why["limit"], "max_step_payload_mb");
    assert!(
        why["detail"].as_str().unwrap_or_default().contains("1 MB"),
        "in the unit the customer configured: {why}"
    );

    // The step that produced it failed too, so the timeline names the node.
    let events = events_of(&app, &key, run["id"].as_str().unwrap()).await;
    let failed_step = events
        .iter()
        .find(|e| e["type"] == "step.failed")
        .expect("the step that broke it is named");
    assert_eq!(failed_step["node"], "start");

    // ------------------------------------------------ the limits are visible
    let (status, slots) = call(&app, "GET", "/v1/usage/slots", &key, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(slots["maxStepPayloadMb"], 1);
    assert_eq!(slots["maxSteps"], 500);
    assert_eq!(
        slots["maxRunMinutes"], 30,
        "the same numbers the engine enforces: {slots}"
    );

    /* An organisation billing has not written a row for gets the early-access
    tier rather than no limits at all — the dangerous default. */
    sqlx::query("DELETE FROM tenant_limits WHERE org_id = $1")
        .bind(org)
        .execute(&owner)
        .await
        .expect("clear limits");
    let (_, slots) = call(&app, "GET", "/v1/usage/slots", &key, None).await;
    assert_eq!(slots["maxRunMinutes"], 30);
    assert_eq!(slots["maxStepPayloadMb"], 10);
    assert_eq!(slots["maxSteps"], 500);

    owner.close().await;
}

async fn set_limits(owner: &PgPool, org: Uuid, minutes: i32, mb: i32, steps: i32) {
    sqlx::query(
        "INSERT INTO tenant_limits (org_id, max_run_minutes, max_step_payload_mb, max_steps)
         VALUES ($1, $2, $3, $4)
         ON CONFLICT (org_id) DO UPDATE
           SET max_run_minutes = EXCLUDED.max_run_minutes,
               max_step_payload_mb = EXCLUDED.max_step_payload_mb,
               max_steps = EXCLUDED.max_steps",
    )
    .bind(org)
    .bind(minutes)
    .bind(mb)
    .bind(steps)
    .execute(owner)
    .await
    .expect("limits");
}

async fn run_and_settle(app: &Router, key: &str, input: Value) -> Value {
    let (status, body) = call(
        app,
        "POST",
        "/v1/runs",
        key,
        Some(&json!({ "workflow": "four", "input": input }).to_string()),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    let id = body["id"].as_str().expect("id").to_string();

    for _ in 0..400 {
        let (_, run) = call(app, "GET", &format!("/v1/runs/{id}"), key, None).await;
        if matches!(
            run["state"].as_str(),
            Some("completed" | "failed" | "cancelled")
        ) {
            return run;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    panic!("run {id} never finished");
}

/// The `run.failed` payload: what a customer is shown when a run stops.
async fn failure(app: &Router, key: &str, id: &str) -> Value {
    events_of(app, key, id)
        .await
        .into_iter()
        .find(|e| e["type"] == "run.failed")
        .map(|e| e["payload"].clone())
        .expect("a failed run says why")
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

fn router(pool: &PgPool, payloads: Arc<PayloadStore>) -> Router {
    api::router(AppState {
        metrics: Arc::new(api::observe::Metrics::default()),
        pool: pool.clone(),
        limits: Arc::new(RateLimiter::per_minute(1_000_000)),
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
    let bytes = axum::body::to_bytes(res.into_body(), 1 << 24)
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
