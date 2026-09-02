//! Alerting: a rule fires once, says the number, and leaves evidence.
//!
//! Three things are checked, and each is a way an alerter fails in production
//! rather than in a demo. It fires when the figure crosses the line and not
//! when it does not. It fires *once* — the window is the throttle, and an
//! alerter that repeats itself every tick is one somebody mutes, which is the
//! same as having none. And the firing is in the chain as well as in the
//! operational list, because a notification can be lost and "were we told" has
//! to be answerable from something that cannot be.

use std::sync::Arc;

use api::auth::{AppState, RateLimiter, mint};
use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode},
};
use chrono::{Duration, Utc};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use trazium_core::payload::PayloadStore;
use uuid::Uuid;

const TEST_DB: &str = "trazium_alerts_test";

#[tokio::test]
async fn a_rule_fires_once_and_leaves_evidence() {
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

    let db = PgPool::connect(&owner_url).await.expect("connect owner");
    let org: Uuid =
        sqlx::query_scalar("INSERT INTO orgs (name, slug) VALUES ('Acme','alerts') RETURNING id")
            .fetch_one(&db)
            .await
            .expect("org");
    sqlx::query(
        "INSERT INTO workflows (org_id, slug, name, created_by, updated_by)
         VALUES ($1, 'screening', 'Screening', 'test', 'test')",
    )
    .bind(org)
    .execute(&db)
    .await
    .expect("workflow");
    let hash = "a".repeat(64);
    sqlx::query(
        "INSERT INTO definitions (org_id, def_hash, content, created_by)
         VALUES ($1, $2, '{}'::jsonb, 'test')",
    )
    .bind(org)
    .bind(&hash)
    .execute(&db)
    .await
    .expect("definition");

    let key = seed_key(&db, org, &["read", "write", "admin"]).await;
    let store = Arc::new(PayloadStore::Fs(trazium_core::payload::FsStore::new(
        std::env::temp_dir().join(format!("trazium-alerts-{}", Uuid::new_v4())),
    )));
    let pool = api::db::connect(&app_url);
    let app = router(&pool, store.clone());

    // ------------------------------------------------------- the refusals
    for (body, why) in [
        (
            json!({"name": "Spend", "metric": "spend", "threshold": 10,
                   "windowMinutes": 15, "channel": "slack", "target": "https://x.invalid"}),
            "nothing here knows what a model costs, so a rule about it would never fire",
        ),
        (
            json!({"name": "Fails", "metric": "failure_rate", "threshold": 10,
                   "windowMinutes": 0, "channel": "slack", "target": "https://x.invalid"}),
            "a zero window is `tell me every tick`, which is how an alerter gets muted",
        ),
        (
            json!({"name": "Fails", "metric": "failure_rate", "threshold": 10,
                   "windowMinutes": 15, "channel": "pigeon", "target": "x"}),
            "an unknown channel is a rule that fires into nothing",
        ),
    ] {
        let (status, answer) = call(&app, "POST", "/v1/alerts/rules", &key, Some(&body)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{why}: {answer}");
    }

    // ----------------------------------------------------------- the rule
    let (status, rule) = call(
        &app,
        "POST",
        "/v1/alerts/rules",
        &key,
        Some(&json!({
            "name": "Screening failures",
            "metric": "failure_rate",
            "threshold": 25,
            "windowMinutes": 60,
            "workflows": ["screening"],
            "channel": "webhook",
            /* Unreachable on purpose: delivery is best effort, and a firing
            whose notification failed is still a firing. */
            "target": "http://127.0.0.1:1/hook"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{rule}");
    assert_eq!(rule["firedCount"], 0);
    let rule_id = rule["id"].as_str().expect("id").to_string();

    /* The change is in the organisation's chain, not only in the table: who
    wrote the rule is a question asked precisely when something went
    unnoticed. */
    let control = api::refs::control_run(org);
    let (_, events) = call(
        &app,
        "GET",
        &format!("/v1/runs/{control}/events"),
        &key,
        None,
    )
    .await;
    let created = events["events"]
        .as_array()
        .expect("events")
        .iter()
        .find(|e| e["type"] == "alert.rule.created")
        .expect("the rule's creation is in the chain");
    assert_eq!(created["payload"]["rule"], "Screening failures");
    assert!(
        created["actor"].as_str().unwrap().starts_with("token:"),
        "{created}"
    );

    // ------------------------------------------- under the line, silent
    let now = Utc::now();
    for state in ["completed", "completed", "completed", "failed"] {
        seed_run(&db, org, &hash, state, now - Duration::minutes(5)).await;
    }
    let fired = trazium_runtime::alerts::sweep(&pool, &store)
        .await
        .expect("sweep");
    assert_eq!(
        fired, 0,
        "one failure in four is 25%, which is not over 25%"
    );

    // ------------------------------------------------ over it, once
    seed_run(&db, org, &hash, "failed", now - Duration::minutes(5)).await;
    let fired = trazium_runtime::alerts::sweep(&pool, &store)
        .await
        .expect("sweep");
    assert_eq!(fired, 1, "two in five is 40%");

    let fired = trazium_runtime::alerts::sweep(&pool, &store)
        .await
        .expect("sweep");
    assert_eq!(
        fired, 0,
        "the window is the throttle: a rule that fired waits before firing again"
    );

    // -------------------------------------------------- what it said
    let (status, firings) = call(&app, "GET", "/v1/alerts/events", &key, None).await;
    assert_eq!(status, StatusCode::OK, "{firings}");
    assert_eq!(firings.as_array().map(Vec::len), Some(1));
    let firing = &firings[0];
    assert_eq!(firing["ruleName"], "Screening failures");
    assert_eq!(firing["severity"], "warning", "over, but not twice over");
    assert_eq!(firing["observed"], 40.0);
    assert_eq!(firing["threshold"], 25.0);
    assert!(
        firing["message"].as_str().unwrap().contains("40.0%"),
        "the sentence carries the number: {firing}"
    );
    assert!(firing["acknowledgedBy"].is_null());

    let (_, events) = call(
        &app,
        "GET",
        &format!("/v1/runs/{control}/events"),
        &key,
        None,
    )
    .await;
    let in_chain = events["events"]
        .as_array()
        .expect("events")
        .iter()
        .find(|e| e["type"] == "alert.fired")
        .expect("a firing is evidence, not only a notification");
    assert_eq!(in_chain["payload"]["observed"], 40.0);
    assert_eq!(in_chain["actor"], "alerter");

    let (status, verified) = call(
        &app,
        "POST",
        &format!("/v1/runs/{control}/verify"),
        &key,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(verified["exitCode"], 0, "the history verifies: {verified}");

    // --------------------------------------------------- acknowledging
    let id = firing["id"].as_str().unwrap();
    let (status, _) = call(
        &app,
        "POST",
        &format!("/v1/alerts/events/{id}/ack"),
        &key,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, firings) = call(&app, "GET", "/v1/alerts/events", &key, None).await;
    assert_eq!(
        firings.as_array().map(Vec::len),
        Some(1),
        "acknowledging is not deleting"
    );
    assert!(
        firings[0]["acknowledgedBy"]
            .as_str()
            .unwrap()
            .starts_with("token:")
    );

    let (status, _) = call(
        &app,
        "POST",
        &format!("/v1/alerts/events/{id}/ack"),
        &key,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "somebody already has it");

    // -------------------------------------------------------- silencing
    let (status, _) = call(
        &app,
        "PATCH",
        &format!("/v1/alerts/rules/{rule_id}"),
        &key,
        Some(&json!({"enabled": false})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (_, events) = call(
        &app,
        "GET",
        &format!("/v1/runs/{control}/events"),
        &key,
        None,
    )
    .await;
    let silenced = events["events"]
        .as_array()
        .expect("events")
        .iter()
        .find(|e| e["type"] == "alert.rule.updated")
        .expect("silencing an alert is the change most worth recording");
    assert_eq!(silenced["payload"]["enabled"], false);
    assert_eq!(
        silenced["payload"]["from"]["enabled"], true,
        "what it was, beside what it is: {silenced}"
    );

    /* A silenced rule is not evaluated at all, so the throttle is not what is
    being observed here. */
    sqlx::query("UPDATE alert_rules SET last_fired_at = NULL WHERE org_id = $1")
        .bind(org)
        .execute(&db)
        .await
        .expect("rewind");
    let fired = trazium_runtime::alerts::sweep(&pool, &store)
        .await
        .expect("sweep");
    assert_eq!(fired, 0, "a silenced rule says nothing");

    // ---------------------------------------------------------- deletion
    let (status, _) = call(
        &app,
        "DELETE",
        &format!("/v1/alerts/rules/{rule_id}"),
        &key,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, firings) = call(&app, "GET", "/v1/alerts/events", &key, None).await;
    assert_eq!(
        firings.as_array().map(Vec::len),
        Some(0),
        "a rule's firings go with it; the chain keeps the history"
    );

    db.close().await;
}

async fn seed_run(db: &PgPool, org: Uuid, hash: &str, state: &str, started: chrono::DateTime<Utc>) {
    sqlx::query(
        "INSERT INTO runs (org_id, workflow_slug, env_slug, def_hash, state, trigger,
                           started_at, duration_ms)
         VALUES ($1, 'screening', 'prod', $2, $3::run_state, 'manual', $4, 1000)",
    )
    .bind(org)
    .bind(hash)
    .bind(state)
    .bind(started)
    .execute(db)
    .await
    .expect("run");
}

fn router(pool: &PgPool, payloads: Arc<PayloadStore>) -> Router {
    api::router(AppState {
        metrics: Arc::new(api::observe::Metrics::default()),
        pool: pool.clone(),
        limits: Arc::new(RateLimiter::per_minute(1_000_000)),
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
    body: Option<&Value>,
) -> (StatusCode, Value) {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", format!("Bearer {token}"));
    let req = match body {
        Some(b) => req
            .header("content-type", "application/json")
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

async fn seed_key(db: &PgPool, org: Uuid, scopes: &[&str]) -> String {
    let minted = mint("api");
    sqlx::query(
        "INSERT INTO api_tokens (org_id, name, prefix, token_hash, scopes, created_by)
         VALUES ($1, 'test', $2, $3, $4::text[]::token_scope[], 'test')",
    )
    .bind(org)
    .bind(&minted.prefix)
    .bind(&minted.hash)
    .bind(scopes)
    .execute(db)
    .await
    .expect("insert token");
    minted.secret
}
