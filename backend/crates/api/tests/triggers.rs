//! Three ways a run starts, and a log that tells them apart.
//!
//!   1. a curl to a webhook creates a run with the posted body as its input;
//!   2. a signed hook accepts the signature it was given and refuses every
//!      other one — with the same answer it gives an unknown URL, because a
//!      probe learning the difference learns which URLs are real;
//!   3. a schedule fires close enough to its minute to be a schedule;
//!   4. `runs.trigger` and the `run.started` event both say which origin, so
//!      "who started this?" has an answer.

use std::sync::Arc;

use api::{
    auth::{AppState, RateLimiter, mint},
    hooks::sign,
};
use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode},
};
use chrono::Utc;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use trazium_core::payload::PayloadStore;
use uuid::Uuid;

const TEST_DB: &str = "trazium_triggers_test";

const HOOKED: &str = r#"
version: 1
name: hooked
nodes:
  - id: inbound
    type: trigger.webhook
    config: { path: /hooks/hooked }
  - id: seen
    type: logic.merge
edges:
  - { from: inbound, to: seen }
"#;

/// Every second, so a test can watch it fire without waiting for a minute to
/// turn over.
const NIGHTLY: &str = r#"
version: 1
name: nightly
nodes:
  - id: tick
    type: trigger.cron
    config: { cron: "* * * * * *" }
  - id: seen
    type: logic.merge
edges:
  - { from: tick, to: seen }
"#;

#[tokio::test]
async fn a_run_starts_three_ways_and_the_log_says_which() {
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
        sqlx::query_scalar("INSERT INTO orgs (name, slug) VALUES ('Acme','triggers') RETURNING id")
            .fetch_one(&owner)
            .await
            .expect("org");
    for slug in ["hooked", "nightly"] {
        sqlx::query(
            "INSERT INTO workflows (org_id, slug, name, created_by, updated_by)
             VALUES ($1, $2, $2, 'test', 'test')",
        )
        .bind(org)
        .bind(slug)
        .execute(&owner)
        .await
        .expect("workflow");
    }
    let key = seed_key(&owner, org, &["read", "write", "deploy"]).await;

    let store = Arc::new(PayloadStore::Fs(trazium_core::payload::FsStore::new(
        std::env::temp_dir().join(format!("trazium-triggers-{}", Uuid::new_v4())),
    )));
    let pool = api::db::connect(&app_url);
    let app = router(&pool, store.clone());
    trazium_runtime::queue::start(&pool, &store, 2);

    for (slug, source) in [("hooked", HOOKED), ("nightly", NIGHTLY)] {
        let (status, body) = call(&app, "POST", "/v1/definitions", Some(&key), Some(source)).await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        let hash = body["defHash"].as_str().expect("hash").to_string();
        let (status, _) = call(
            &app,
            "PUT",
            &format!("/v1/workflows/{slug}/refs/prod"),
            Some(&key),
            Some(&json!({ "defHash": hash }).to_string()),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
    }

    // ----------------------------------------------------------- 1. webhook
    let (status, hook) = call(
        &app,
        "PUT",
        "/v1/workflows/hooked/hooks/prod",
        Some(&key),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{hook}");
    let url = hook["url"].as_str().expect("a url").to_string();
    let secret = hook["secret"].as_str().expect("a secret").to_string();
    let path = url.split("/v1/").nth(1).expect("a path");
    let path = format!("/v1/{path}");
    assert!(hook["url"].as_str().unwrap().contains("/v1/hooks/"));

    let payload = r#"{"candidate":"ada","score":91}"#;
    let (status, body) = call_signed(
        &app,
        &path,
        payload,
        Some(&sign(&secret, payload.as_bytes())),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    let webhook_run = body["runId"].as_str().expect("a run id").to_string();

    let run = settle(&app, &key, &webhook_run).await;
    assert_eq!(run["state"], "completed", "{run}");
    assert_eq!(run["trigger"], "webhook", "the origin is recorded: {run}");

    /* The posted body IS the run's input, which is the whole point of a
    webhook: the workflow reads what the sender sent. */
    let started = events_of(&app, &key, &webhook_run)
        .await
        .into_iter()
        .find(|e| e["type"] == "run.started")
        .expect("a run says how it started");
    assert_eq!(started["payload"]["input"]["candidate"], "ada");
    assert_eq!(started["payload"]["input"]["score"], 91);
    assert_eq!(started["payload"]["trigger"], "webhook");

    // ------------------------------------------------------- 2. signatures
    let (status, _) = call_signed(&app, &path, payload, Some("sha256=deadbeef")).await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "a wrong signature is refused"
    );

    let (status, _) = call_signed(&app, &path, payload, None).await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "a signed hook does not accept unsigned calls"
    );

    /* A signature for a different body must not open the door — this is the
    replay a customer is protected from, not just a typo. */
    let (status, _) = call_signed(
        &app,
        &path,
        r#"{"candidate":"someone else"}"#,
        Some(&sign(&secret, payload.as_bytes())),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, _) = call_signed(&app, "/v1/hooks/never-existed", payload, None).await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "and an unknown URL answers the same way, so a probe learns nothing"
    );

    // Rotating replaces the token: the old URL stops working immediately.
    let (_, rotated) = call(
        &app,
        "PUT",
        "/v1/workflows/hooked/hooks/prod",
        Some(&key),
        None,
    )
    .await;
    assert_ne!(rotated["url"], hook["url"], "a rotation is a new URL");
    let (status, _) = call_signed(
        &app,
        &path,
        payload,
        Some(&sign(&secret, payload.as_bytes())),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "the old URL is gone");

    // ---------------------------------------------------------- 3. schedule
    trazium_runtime::schedule::reconcile(&pool)
        .await
        .expect("reconcile");

    let scheduled: (String, chrono::DateTime<Utc>) = sqlx::query_as(
        "SELECT cron, next_run_at FROM schedules WHERE org_id = $1 AND workflow_slug = 'nightly'",
    )
    .bind(org)
    .fetch_one(&owner)
    .await
    .expect("the promotion created a schedule");
    assert_eq!(scheduled.0, "* * * * * * *", "five fields were widened");

    /* The timetable as the application reads it: reconciled from the
    promotion, never authored, which is why nothing here creates one. */
    let (status, timetable) = call(&app, "GET", "/v1/schedules", Some(&key), None).await;
    assert_eq!(status, StatusCode::OK, "{timetable}");
    assert_eq!(timetable.as_array().map(Vec::len), Some(1), "{timetable}");
    assert_eq!(timetable[0]["workflow"], "nightly");
    assert_eq!(timetable[0]["createdBy"], "promotion", "nobody authored it");
    assert!(timetable[0]["enabled"].as_bool().unwrap());
    let schedule_id = timetable[0]["id"].as_str().expect("id").to_string();

    api::runs::start_scheduler(pool.clone(), store.clone());

    let fired = wait_for_trigger(&app, &key, "cron").await;
    assert_eq!(fired["workflow"], "nightly");
    let late = (Utc::now()
        - fired["startedAt"]
            .as_str()
            .unwrap()
            .parse::<chrono::DateTime<Utc>>()
            .unwrap())
    .num_seconds()
    .abs();
    assert!(
        late < 5,
        "a schedule fires within five seconds of its turn, not {late}"
    );

    let started = events_of(&app, &key, fired["id"].as_str().unwrap())
        .await
        .into_iter()
        .find(|e| e["type"] == "run.started")
        .expect("a run says how it started");
    assert_eq!(started["payload"]["trigger"], "cron");
    assert_eq!(started["actor"], "schedule");

    /* Pausing is the one operational fact about a schedule, and it survives a
    reconcile: somebody who paused an entry at 3am did not mean "until the next
    deploy". */
    let (status, _) = call(
        &app,
        "PATCH",
        &format!("/v1/schedules/{schedule_id}"),
        Some(&key),
        Some(&json!({ "enabled": false }).to_string()),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    trazium_runtime::schedule::reconcile(&pool)
        .await
        .expect("reconcile");
    let (_, timetable) = call(&app, "GET", "/v1/schedules", Some(&key), None).await;
    assert!(
        !timetable[0]["enabled"].as_bool().unwrap(),
        "a pause is not undone by reconciling: {timetable}"
    );

    // ------------------------------------------------- 4. all three, distinct
    let (_, manual) = call(
        &app,
        "POST",
        "/v1/runs",
        Some(&key),
        Some(&json!({ "workflow": "hooked", "input": { "by": "hand" } }).to_string()),
    )
    .await;
    settle(&app, &key, manual["id"].as_str().expect("id")).await;

    let (_, all) = call(&app, "GET", "/v1/runs?limit=100", Some(&key), None).await;
    let triggers: std::collections::BTreeSet<&str> = all
        .as_array()
        .expect("runs")
        .iter()
        .filter_map(|r| r["trigger"].as_str())
        .collect();
    assert_eq!(
        triggers,
        ["cron", "manual", "webhook"].into_iter().collect(),
        "the three origins are distinguishable in the log: {triggers:?}"
    );

    // A promotion that drops the cron trigger stops the schedule.
    let (_, body) = call(
        &app,
        "POST",
        "/v1/definitions",
        Some(&key),
        Some(
            &NIGHTLY
                .replace("trigger.cron", "trigger.manual")
                .replace("    config: { cron: \"* * * * * *\" }\n", ""),
        ),
    )
    .await;
    let hash = body["defHash"].as_str().expect("hash").to_string();
    call(
        &app,
        "PUT",
        "/v1/workflows/nightly/refs/prod",
        Some(&key),
        Some(&json!({ "defHash": hash }).to_string()),
    )
    .await;
    trazium_runtime::schedule::reconcile(&pool)
        .await
        .expect("reconcile");

    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM schedules WHERE org_id = $1")
        .bind(org)
        .fetch_one(&owner)
        .await
        .expect("count");
    assert_eq!(
        left, 0,
        "promoting a definition without a cron trigger stops the schedule"
    );

    owner.close().await;
}

async fn wait_for_trigger(app: &Router, key: &str, trigger: &str) -> Value {
    for _ in 0..200 {
        let (_, body) = call(app, "GET", "/v1/runs?limit=100", Some(key), None).await;
        if let Some(run) = body
            .as_array()
            .and_then(|rs| rs.iter().find(|r| r["trigger"] == trigger).cloned())
        {
            return run;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    panic!("nothing was started by {trigger}");
}

async fn settle(app: &Router, key: &str, id: &str) -> Value {
    for _ in 0..400 {
        let (_, run) = call(app, "GET", &format!("/v1/runs/{id}"), Some(key), None).await;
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

async fn events_of(app: &Router, key: &str, id: &str) -> Vec<Value> {
    let (_, body) = call(
        app,
        "GET",
        &format!("/v1/runs/{id}/events?limit=500"),
        Some(key),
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

/// A call to a hook, as an outside system makes it: no bearer token, an
/// optional signature header.
async fn call_signed(
    app: &Router,
    uri: &str,
    body: &str,
    signature: Option<&str>,
) -> (StatusCode, Value) {
    let mut req = Request::builder()
        .method("POST")
        .uri(uri)
        .header("content-type", "application/json");
    if let Some(signature) = signature {
        req = req.header("x-trazium-signature", signature);
    }
    let res = app
        .clone()
        .oneshot(req.body(Body::from(body.to_string())).expect("request"))
        .await
        .expect("response");
    let status = res.status();
    let bytes = axum::body::to_bytes(res.into_body(), 1 << 20)
        .await
        .expect("body");
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn call(
    app: &Router,
    method: &str,
    uri: &str,
    token: Option<&str>,
    body: Option<&str>,
) -> (StatusCode, Value) {
    let mut req = Request::builder().method(method).uri(uri);
    if let Some(token) = token {
        req = req.header("authorization", format!("Bearer {token}"));
    }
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
