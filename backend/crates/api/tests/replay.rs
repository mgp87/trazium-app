//! Running it again, from the step that broke.
//!
//! The DoD, literally: a six-node workflow fails at the fourth step; the replay
//! does not re-execute the first three, and it completes. "Does not re-execute"
//! is checked in the log rather than inferred from a duration — the child's
//! chain holds no `step.started` for those nodes, and the provider is asked
//! exactly once more than it was asked before.
//!
//! The failure is a provider that is down and then is not, because that is the
//! replay somebody actually needs: nothing about the definition or the input
//! was wrong, and re-running the whole thing would pay for three steps that
//! already worked.
//!
//! A replay is a new run. The failure stays in the log exactly as it happened —
//! a system where somebody can rewrite a run into a success is the thing this
//! product exists to make impossible — and the second attempt is its own chain
//! that names its parent and carries, per reused step, the seq it came from.

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use api::auth::{AppState, RateLimiter, mint};
use axum::{
    Json as AxumJson, Router,
    body::Body,
    http::{Request, StatusCode},
    routing::post,
};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use trazium_core::payload::PayloadStore;
use uuid::Uuid;

const TEST_DB: &str = "trazium_replay_test";
const KEY: &str = "sk-test-the-customers-own-key";

/// Six nodes, and the fourth is the one that can fail on a bad day.
fn screening(base: &str) -> String {
    format!(
        r#"
version: 1
name: screening
nodes:
  - id: inbound
    type: trigger.webhook
  - id: normalise
    type: logic.merge
  - id: checked
    type: validate.assert
    config: {{ path: role, equals: platform engineer }}
  - id: score
    type: model.llm
    config:
      provider: anthropic
      model: claude-sonnet-4-5
      base_url: {base}
      credentials: "{{{{secrets.model_key}}}}"
      system: You score candidates.
      prompt: "Score {{{{ candidate.name }}}}."
      max_tokens: 256
  - id: threshold
    type: logic.merge
  - id: recorded
    type: logic.merge
edges:
  - {{ from: inbound, to: normalise }}
  - {{ from: normalise, to: checked }}
  - {{ from: checked, to: score }}
  - {{ from: score, to: threshold }}
  - {{ from: threshold, to: recorded }}
"#
    )
}

#[tokio::test]
async fn a_replay_resumes_from_the_step_that_broke() {
    let Ok(admin_url) = std::env::var("TEST_DATABASE_URL") else {
        eprintln!("TEST_DATABASE_URL unset — skipping the database tests");
        return;
    };

    /* The provider refuses the first call and answers every one after it: an
    outage that has ended, which is the situation a replay exists for. */
    let asked = Arc::new(AtomicUsize::new(0));
    let base = provider_server(asked.clone()).await;

    /* The fake provider lives on 127.0.0.1, which the engine refuses by
    default — a `base_url` pointing inside our own network is how a definition
    would ask the engine to fetch a metadata endpoint (F-072). A deployment
    with the model next door says so explicitly, and so does this test. */
    unsafe { std::env::set_var("TRAZIUM_ALLOW_INTERNAL_BASE_URLS", "1") };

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
        sqlx::query_scalar("INSERT INTO orgs (name, slug) VALUES ('Acme','replay') RETURNING id")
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
    let key = seed_key(&owner, org, &["read", "write", "deploy", "admin"]).await;

    let store = Arc::new(PayloadStore::Fs(trazium_core::payload::FsStore::new(
        std::env::temp_dir().join(format!("trazium-replay-{}", Uuid::new_v4())),
    )));
    let pool = api::db::connect(&app_url);
    let app = router(&pool, store.clone());
    trazium_runtime::queue::start(&pool, &store, 2);

    let (status, body) = call(
        &app,
        "POST",
        "/v1/credentials",
        &key,
        Some(&json!({
            "name": "model_key",
            "provider": "anthropic",
            "env": "prod",
            "value": KEY,
            "skipValidation": true,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");

    // ------------------------------------------------ 1. it fails at step 4
    let parent = deploy_and_run(&app, &key, &screening(&base)).await;
    let parent_id = parent["id"].as_str().expect("id").to_string();
    assert_eq!(parent["state"], "failed", "the provider was down: {parent}");
    assert_eq!(
        asked.load(Ordering::SeqCst),
        1,
        "and it was asked exactly once"
    );

    let events = events_of(&app, &key, &parent_id).await;
    let done: Vec<&str> = events
        .iter()
        .filter(|e| e["type"] == "step.completed")
        .filter_map(|e| e["node"].as_str())
        .collect();
    assert_eq!(
        done,
        vec!["inbound", "normalise", "checked"],
        "three steps of six got through: {events:#?}"
    );

    /* Where the replay starts: the seq of the failed step. This is what the
    "Replay from here" button on a step has in hand — a step knows the chain
    positions it folds. */
    let broke = events
        .iter()
        .find(|e| e["type"] == "step.failed")
        .expect("the step said so itself");
    assert_eq!(broke["node"], "score");
    let from_seq = broke["seq"].as_i64().expect("a seq");

    // ------------------------------------------------------- 2. the replay
    let (status, child) = call(
        &app,
        "POST",
        &format!("/v1/runs/{parent_id}/replay"),
        &key,
        Some(&json!({ "fromSeq": from_seq })),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{child}");
    let child_id = child["id"].as_str().expect("id").to_string();
    assert_ne!(child_id, parent_id, "a replay is a new run, not an edit");
    assert_eq!(
        child["parentRunId"].as_str(),
        Some(parent_id.as_str()),
        "and it says whose second attempt it is"
    );
    assert_eq!(child["resumedFrom"].as_i64(), Some(from_seq));
    assert_eq!(
        child["defHash"], parent["defHash"],
        "the definition is the parent's, by hash — replaying against whatever \
         is promoted now would answer a different question"
    );

    let child_run = settle(&app, &key, &child_id).await;
    assert_eq!(child_run["state"], "completed", "{child_run}");

    // ------------------------------- 3. the first three did not run again
    let child_events = events_of(&app, &key, &child_id).await;
    let restarted: Vec<&str> = child_events
        .iter()
        .filter(|e| e["type"] == "step.started")
        .filter_map(|e| e["node"].as_str())
        .collect();
    assert_eq!(
        restarted,
        vec!["score", "threshold", "recorded"],
        "only the failed step and what follows it executed: {child_events:#?}"
    );
    assert_eq!(
        asked.load(Ordering::SeqCst),
        2,
        "the provider was asked once more, not once per step"
    );

    /* Carried over, and each says where from — so "these three did not run" is
    checkable rather than a claim the API makes about itself. */
    for node in ["inbound", "normalise", "checked"] {
        let carried = child_events
            .iter()
            .find(|e| e["type"] == "step.completed" && e["node"] == node)
            .unwrap_or_else(|| panic!("`{node}` is in the child's chain"));
        assert_eq!(
            carried["payload"]["replayed_from"]["run"].as_str(),
            Some(parent_id.as_str()),
            "`{node}` names the run its result came from"
        );
        let source = carried["payload"]["replayed_from"]["seq"]
            .as_i64()
            .expect("a seq in the parent");
        assert!(
            source < from_seq,
            "`{node}` came from before the step being replayed"
        );

        // And the parent's own event at that seq is the one it points at.
        let original = events
            .iter()
            .find(|e| e["seq"].as_i64() == Some(source))
            .expect("that seq exists in the parent");
        assert_eq!(original["node"], node);
        assert_eq!(original["type"], "step.completed");
        assert_eq!(
            original["payload"]["output"], carried["payload"]["output"],
            "and carries the same output, not a re-derived one"
        );
    }

    // The parent is untouched: a replay adds a run, it does not edit one.
    let after = events_of(&app, &key, &parent_id).await;
    assert_eq!(
        after.len(),
        events.len(),
        "the failure stays in the log exactly as it happened"
    );
    let (_, reread) = call(&app, "GET", &format!("/v1/runs/{parent_id}"), &key, None).await;
    assert_eq!(reread["state"], "failed");
    assert!(
        reread["parentRunId"].is_null(),
        "the parent is nobody's replay"
    );

    // ------------------------------------------- 4. the child's chain holds
    let (status, report) = call(
        &app,
        "POST",
        &format!("/v1/runs/{child_id}/verify"),
        &key,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{report}");
    assert_eq!(
        report["exitCode"], 0,
        "a carried step is hashed into the child's chain like any other: {report}"
    );

    // ----------------------------------------------------- 5. what it refuses
    let (status, body) = call(
        &app,
        "POST",
        &format!("/v1/runs/{parent_id}/replay"),
        &key,
        Some(&json!({ "fromSeq": 0 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");

    let (status, body) = call(
        &app,
        "POST",
        &format!("/v1/runs/{}/replay", Uuid::new_v4()),
        &key,
        Some(&json!({ "fromSeq": 2 })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "a run nobody has, and another tenant's, look the same: {body}"
    );

    /* A run still going has a log that is still growing, so "the steps before
    seq N" is a moving answer. */
    let pending: Uuid = sqlx::query_scalar(
        "INSERT INTO runs (org_id, workflow_slug, env_slug, def_hash, state, trigger)
         VALUES ($1, 'screening', 'prod', $2, 'running', 'manual') RETURNING id",
    )
    .bind(org)
    .bind(parent["defHash"].as_str().expect("hash"))
    .fetch_one(&owner)
    .await
    .expect("a run in flight");
    let (status, body) = call(
        &app,
        "POST",
        &format!("/v1/runs/{pending}/replay"),
        &key,
        Some(&json!({ "fromSeq": 2 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(
        body["message"]
            .as_str()
            .unwrap_or_default()
            .contains("still running"),
        "and says why: {body}"
    );

    // A key that may read but not write cannot start a second attempt either.
    let reader = seed_key(&owner, org, &["read"]).await;
    let (status, _) = call(
        &app,
        "POST",
        &format!("/v1/runs/{parent_id}/replay"),
        &reader,
        Some(&json!({ "fromSeq": from_seq })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    owner.close().await;
}

/// A provider that is down for exactly one call.
async fn provider_server(asked: Arc<AtomicUsize>) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("addr"));

    let app = Router::new().route(
        "/v1/messages",
        post(move |req: axum::extract::Request| {
            let asked = asked.clone();
            async move {
                if req.headers().get("x-api-key").and_then(|v| v.to_str().ok()) != Some(KEY) {
                    return (
                        StatusCode::UNAUTHORIZED,
                        AxumJson(json!({ "error": "who are you" })),
                    );
                }

                if asked.fetch_add(1, Ordering::SeqCst) == 0 {
                    return (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        AxumJson(json!({ "error": { "message": "overloaded" } })),
                    );
                }
                (
                    StatusCode::OK,
                    AxumJson(json!({
                        "content": [{ "type": "text", "text": "{\"score\": 91}" }],
                        "model": "claude-sonnet-4-5-20260101",
                        "usage": { "input_tokens": 11, "output_tokens": 7 },
                    })),
                )
            }
        }),
    );

    tokio::spawn(async move {
        axum::serve(listener, app).await.ok();
    });
    base
}

/// Push, promote, run, wait.
async fn deploy_and_run(app: &Router, key: &str, definition: &str) -> Value {
    let (status, body) = call(
        app,
        "POST",
        "/v1/definitions",
        key,
        Some(&json!(definition)),
    )
    .await;
    assert!(
        status == StatusCode::CREATED || status == StatusCode::OK,
        "{body}"
    );
    let hash = body["defHash"].as_str().expect("hash").to_string();
    let (status, body) = call(
        app,
        "PUT",
        "/v1/workflows/screening/refs/prod",
        key,
        Some(&json!({ "defHash": hash })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (_, run) = call(
        app,
        "POST",
        "/v1/runs",
        key,
        Some(&json!({
            "workflow": "screening",
            "input": { "candidate": { "name": "Ada" }, "role": "platform engineer" },
        })),
    )
    .await;
    settle(app, key, run["id"].as_str().expect("id")).await
}

async fn settle(app: &Router, key: &str, id: &str) -> Value {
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
    body: Option<&Value>,
) -> (StatusCode, Value) {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", format!("Bearer {token}"));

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
