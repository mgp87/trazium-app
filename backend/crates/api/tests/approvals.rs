//! A run that waits for a person.
//!
//!   1. an approval parks the run — `waiting_approval`, and holding no
//!      concurrency slot while somebody thinks;
//!   2. deciding from the API resumes it, and the run leaves by the edge the
//!      decision is labelled with;
//!   3. the event carries the real actor and the comment, and the request
//!      recorded what the person was shown;
//!   4. a link token decides exactly one approval and nothing else;
//!   5. nobody deciding in time is itself a decision, swept by the clock.

use std::sync::Arc;

use api::{
    approvals::link_token,
    auth::{AppState, RateLimiter, mint},
};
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

const TEST_DB: &str = "trazium_approvals_test";

/// Advance needs a person; reject does not. Two edges out of the approval,
/// labelled with the two decisions — which is how a definition says what each
/// one means.
fn definition(timeout: Option<i64>) -> String {
    let timeout = timeout
        .map(|m| format!("\n      timeout_minutes: {m}"))
        .unwrap_or_default();
    format!(
        r#"
version: 1
name: screening
nodes:
  - id: inbound
    type: trigger.manual
  - id: sign_off
    type: approval
    config:
      question: "Advance {{{{ candidate.name }}}}?"
      summary: "Scored {{{{ candidate.score }}}} against the rubric."{timeout}
  - id: advance
    type: logic.merge
  - id: hold
    type: logic.merge
edges:
  - {{ from: inbound, to: sign_off }}
  - {{ from: sign_off, to: advance, when: granted }}
  - {{ from: sign_off, to: hold, when: denied }}
"#
    )
}

#[tokio::test]
async fn a_run_waits_for_a_person_and_the_decision_is_evidence() {
    let Ok(admin_url) = std::env::var("TEST_DATABASE_URL") else {
        eprintln!("TEST_DATABASE_URL unset — skipping the database tests");
        return;
    };

    unsafe {
        std::env::set_var(
            "TRAZIUM_MASTER_KEY",
            trazium_core::crypto::generate_master_key(),
        );
    }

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
        sqlx::query_scalar("INSERT INTO orgs (name, slug) VALUES ('Acme','appr') RETURNING id")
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
        std::env::temp_dir().join(format!("trazium-appr-{}", Uuid::new_v4())),
    )));
    let pool = api::db::connect(&app_url);
    let app = router(&pool, store.clone());
    trazium_runtime::queue::start(&pool, &store, 2);

    // ------------------------------------------------------------ 1. parked
    let run = deploy_and_wait(&app, &key, &definition(None), "waiting_approval").await;
    let run_id = run["id"].as_str().expect("id").to_string();

    /* The whole point of parking: a run waiting on a person is not using a
    slot. A customer whose manager is on holiday does not lose a third of
    their concurrency to it. */
    let (_, slots) = call(&app, "GET", "/v1/usage/slots", Some(&key), None).await;
    assert_eq!(
        slots["running"], 0,
        "a parked run holds no concurrency slot: {slots}"
    );
    assert_eq!(slots["queued"], 0, "and is not waiting in the queue either");

    // ------------------------------------------------------- 3. the request
    let (status, waiting) = call(&app, "GET", "/v1/approvals", Some(&key), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(waiting.as_array().map(Vec::len), Some(1), "{waiting}");
    let item = &waiting[0];
    assert_eq!(
        item["question"], "Advance Ada?",
        "the question is rendered from the step's input: {item}"
    );
    assert_eq!(item["summary"], "Scored 91 against the rubric.");
    assert_eq!(item["node"], "sign_off");
    assert!(item["waitingMs"].as_i64().is_some());

    let requested = events_of(&app, &key, &run_id)
        .await
        .into_iter()
        .find(|e| e["type"] == "approval.requested")
        .expect("the request is in the chain");
    assert_eq!(
        requested["payload"]["context_hash"].as_str().map(str::len),
        Some(64),
        "what the person was shown, hashed: {requested}"
    );

    // ------------------------------------------------- 2. decide, and resume
    let seq = item["seq"].as_i64().expect("seq");
    let (status, decided) = call(
        &app,
        "POST",
        &format!("/v1/approvals/{run_id}/{seq}"),
        Some(&key),
        Some(&json!({ "decision": "granted", "comment": "she is clearly ready" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{decided}");

    let run = settle(&app, &key, &run_id).await;
    assert_eq!(run["state"], "completed", "{run}");

    let events = events_of(&app, &key, &run_id).await;
    let granted = events
        .iter()
        .find(|e| e["type"] == "approval.granted")
        .expect("the decision is an event");
    assert!(
        granted["payload"]["actor"]
            .as_str()
            .unwrap_or_default()
            .starts_with("token:"),
        "the real actor, not a service account: {granted}"
    );
    assert_eq!(granted["payload"]["comment"], "she is clearly ready");

    let visited: Vec<&str> = events
        .iter()
        .filter(|e| e["type"] == "step.completed")
        .filter_map(|e| e["node"].as_str())
        .collect();
    assert_eq!(
        visited,
        vec!["inbound", "sign_off", "advance"],
        "granted took the edge labelled `granted`, and `hold` was never entered"
    );

    // Deciding twice is refused, and says nothing about the first decision.
    let (status, _) = call(
        &app,
        "POST",
        &format!("/v1/approvals/{run_id}/{seq}"),
        Some(&key),
        Some(&json!({ "decision": "denied" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // -------------------------------------------------- the other direction
    let run = deploy_and_wait(&app, &key, &definition(None), "waiting_approval").await;
    let run_id = run["id"].as_str().expect("id").to_string();
    let (_, waiting) = call(&app, "GET", "/v1/approvals", Some(&key), None).await;
    let seq = waiting[0]["seq"].as_i64().expect("seq");

    call(
        &app,
        "POST",
        &format!("/v1/approvals/{run_id}/{seq}"),
        Some(&key),
        Some(&json!({ "decision": "denied", "comment": "not this quarter" })),
    )
    .await;
    let run = settle(&app, &key, &run_id).await;
    assert_eq!(run["state"], "completed");
    let visited: Vec<&str> = events_of(&app, &key, &run_id)
        .await
        .iter()
        .filter(|e| e["type"] == "step.completed")
        .filter_map(|e| e["node"].as_str().map(str::to_string))
        .collect::<Vec<_>>()
        .iter()
        .map(|s| Box::leak(s.clone().into_boxed_str()) as &str)
        .collect();
    assert_eq!(visited, vec!["inbound", "sign_off", "hold"]);

    // ------------------------------------------------------- 4. the link
    let run = deploy_and_wait(&app, &key, &definition(None), "waiting_approval").await;
    let run_id = run["id"].as_str().expect("id").to_string();
    let (_, waiting) = call(&app, "GET", "/v1/approvals", Some(&key), None).await;
    let seq = waiting[0]["seq"].as_i64().expect("seq");
    let uuid: Uuid = run_id.parse().expect("a uuid");

    // No credential at all: the endpoint is not open.
    let (status, _) = call(
        &app,
        "POST",
        &format!("/v1/approvals/{run_id}/{seq}"),
        None,
        Some(&json!({ "decision": "granted" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // A token for a different approval does not open this one.
    let wrong = link_token(org, uuid, seq + 1);
    let (status, _) = call(
        &app,
        "POST",
        &format!("/v1/approvals/{run_id}/{seq}?token={wrong}"),
        None,
        Some(&json!({ "decision": "granted" })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "a token is signed for one approval and nothing else"
    );

    let token = link_token(org, uuid, seq);
    let (status, decided) = call(
        &app,
        "POST",
        &format!("/v1/approvals/{run_id}/{seq}?token={token}"),
        None,
        Some(&json!({ "decision": "granted", "comment": "from my phone" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{decided}");
    assert_eq!(
        decided["decidedBy"], "link",
        "and the log says it was decided from a link rather than by an account"
    );
    let run = settle(&app, &key, &run_id).await;
    assert_eq!(run["state"], "completed");

    // --------------------------------------------------------- 5. timeout
    /* Zero minutes: already overdue the moment it parks, which exercises the
    sweep without a test that waits. */
    let run = deploy_and_wait(&app, &key, &definition(Some(0)), "waiting_approval").await;
    let run_id = run["id"].as_str().expect("id").to_string();

    let swept = api::approvals::sweep_overdue(&pool).await.expect("sweep");
    assert_eq!(swept, 1, "nobody deciding in time is itself a decision");

    let run = settle(&app, &key, &run_id).await;
    assert_eq!(run["state"], "completed", "{run}");
    let events = events_of(&app, &key, &run_id).await;
    let denied = events
        .iter()
        .find(|e| e["type"] == "approval.denied")
        .expect("a timeout is recorded like any other decision");
    assert_eq!(
        denied["payload"]["actor"], "timeout",
        "and says it was the clock, not a person: {denied}"
    );

    let visited: Vec<&str> = events
        .iter()
        .filter(|e| e["type"] == "step.completed")
        .filter_map(|e| e["node"].as_str())
        .collect();
    assert_eq!(
        visited,
        vec!["inbound", "sign_off", "hold"],
        "and the run leaves by the edge the definition drew for it"
    );

    // Nothing is left waiting.
    let (_, waiting) = call(&app, "GET", "/v1/approvals", Some(&key), None).await;
    assert_eq!(waiting.as_array().map(Vec::len), Some(0), "{waiting}");

    owner.close().await;
}

async fn deploy_and_wait(app: &Router, key: &str, definition: &str, until: &str) -> Value {
    let (status, body) = call(
        app,
        "POST",
        "/v1/definitions",
        Some(key),
        Some(&json!(definition)),
    )
    .await;
    assert!(
        status == StatusCode::CREATED || status == StatusCode::OK,
        "{body}"
    );
    let hash = body["defHash"].as_str().expect("hash").to_string();
    call(
        app,
        "PUT",
        "/v1/workflows/screening/refs/prod",
        Some(key),
        Some(&json!({ "defHash": hash })),
    )
    .await;

    let (_, run) = call(
        app,
        "POST",
        "/v1/runs",
        Some(key),
        Some(&json!({
            "workflow": "screening",
            "input": { "candidate": { "name": "Ada", "score": 91 } },
        })),
    )
    .await;

    let id = run["id"].as_str().expect("id").to_string();
    for _ in 0..400 {
        let (_, run) = call(app, "GET", &format!("/v1/runs/{id}"), Some(key), None).await;
        if run["state"] == until {
            return run;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    panic!("run {id} never reached {until}");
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

async fn call(
    app: &Router,
    method: &str,
    uri: &str,
    token: Option<&str>,
    body: Option<&Value>,
) -> (StatusCode, Value) {
    let mut req = Request::builder().method(method).uri(uri);
    if let Some(token) = token {
        req = req.header("authorization", format!("Bearer {token}"));
    }
    let req = match body {
        Some(Value::String(yaml)) => req
            .header("content-type", "application/yaml")
            .body(Body::from(yaml.clone())),
        Some(json) => req
            .header("content-type", "application/json")
            .body(Body::from(json.to_string())),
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
