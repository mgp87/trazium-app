//! Cassettes (F-100): a recorded run, replayed without touching the world.
//!
//! Two claims, and they are the DoD:
//!
//!   1. **zero external calls in cassette mode.** The model server counts every
//!      request it receives. A live run bumps it; the cassette run must not,
//!      because a cassette that quietly reaches the network is not a fixture,
//!      it is a bill.
//!   2. **a changed prompt is detected.** Record a cassette, edit the prompt,
//!      replay: the run fails and names the drift rather than serving the old
//!      answer as if the workflow had not changed.

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use api::auth::{AppState, RateLimiter, mint};
use axum::{
    Json as AxumJson, Router,
    body::Body,
    extract::Request as AxumRequest,
    http::{Request, StatusCode},
    routing::post,
};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use trazium_core::payload::PayloadStore;
use uuid::Uuid;

const TEST_DB: &str = "trazium_cassette_test";
const KEY: &str = "sk-test-cassette";

/// The count of requests the model server has answered, shared with the test.
static CALLS: AtomicUsize = AtomicUsize::new(0);

fn definition(base: &str, prompt: &str) -> String {
    format!(
        r#"
version: 1
name: screening
nodes:
  - id: inbound
    type: trigger.manual
  - id: score
    type: model.llm
    config:
      provider: anthropic
      model: claude-sonnet-4-5
      base_url: {base}
      credentials: "{{{{secrets.model_key}}}}"
      prompt: "{prompt}"
  - id: check
    type: validate.assert
    config: {{ path: response, equals: "advance: strong candidate" }}
  - id: done
    type: logic.merge
edges:
  - {{ from: inbound, to: score }}
  - {{ from: score, to: check }}
  - {{ from: check, to: done }}
"#
    )
}

#[tokio::test]
async fn a_cassette_replays_a_run_without_touching_the_world() {
    let Ok(admin_url) = std::env::var("TEST_DATABASE_URL") else {
        eprintln!("TEST_DATABASE_URL unset — skipping the database tests");
        return;
    };

    CALLS.store(0, Ordering::SeqCst);
    let model = model().await;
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
        sqlx::query_scalar("INSERT INTO orgs (name, slug) VALUES ('Acme','cassette') RETURNING id")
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

    // The model's key, so the model node resolves `{{secrets.model_key}}`.
    let app = app_of(&app_url).await;
    let (status, body) = call(
        &app,
        "PUT",
        "/v1/secrets/model_key",
        &key,
        Some(&json!({ "env": "prod", "value": KEY })),
    )
    .await;
    assert!(status.is_success(), "{body}");

    // The workers share the API's store, or a spilled payload written by one is
    // invisible to the other.
    trazium_runtime::queue::start(
        &api::db::connect(&app_url),
        &STORE.get_or_init(store).clone(),
        2,
    );

    // ---------------------------------------------- 1. a live run, recorded
    let live = deploy_and_run(&app, &key, &definition(&model, "Score {{ input.name }}")).await;
    assert_eq!(live["state"], "completed", "{live}");
    let calls_after_live = CALLS.load(Ordering::SeqCst);
    assert!(calls_after_live >= 1, "the live run called the model");

    let (status, cassette) = call(
        &app,
        "POST",
        &format!("/v1/runs/{}/cassette", live["id"].as_str().unwrap()),
        &key,
        Some(&json!({ "name": "screening baseline" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{cassette}");
    let cassette_id = cassette["id"].as_str().expect("an id").to_string();
    assert!(
        cassette["entries"].as_i64().unwrap_or(0) >= 1,
        "it recorded steps"
    );

    // ---------------------------------------- 2. zero external calls on replay
    let before = CALLS.load(Ordering::SeqCst);
    let replay = run_cassette(&app, &key, &cassette_id, "fail").await;
    assert_eq!(
        replay["state"], "completed",
        "the replay finished: {replay}"
    );
    assert_eq!(
        CALLS.load(Ordering::SeqCst),
        before,
        "the cassette run made no external call — that is the whole point"
    );

    // The model node was served from the recording, and the log says so.
    let events = events_of(&app, &key, replay["id"].as_str().unwrap()).await;
    assert!(
        events
            .iter()
            .any(|e| e["type"] == "cassette.hit" && e["node"] == "score"),
        "the model node was a cassette hit: {events:?}"
    );
    // Its output is the recorded one, so a downstream step reads real data.
    assert!(
        events
            .iter()
            .any(|e| e["type"] == "step.completed" && e["node"] == "done"),
        "and the run carried on past it"
    );

    // ------------------------------------------ 3. a changed prompt is caught
    /* The definition changes under the cassette: same workflow, same input, a
    different prompt. The model node's request no longer matches the recording,
    and `fail` says so rather than reaching for the network. */
    let (_, body) = call(
        &app,
        "POST",
        "/v1/definitions",
        &key,
        Some(&json!(definition(&model, "Rank {{ input.name }} strictly"))),
    )
    .await;
    let changed = body["defHash"].as_str().expect("hash").to_string();
    call(
        &app,
        "PUT",
        "/v1/workflows/screening/refs/prod",
        &key,
        Some(&json!({ "defHash": changed })),
    )
    .await;

    let before = CALLS.load(Ordering::SeqCst);
    let drifted = run_cassette(&app, &key, &cassette_id, "fail").await;
    assert_eq!(
        drifted["state"], "failed",
        "a changed prompt against a cassette fails rather than serving the old answer: {drifted}"
    );
    assert_eq!(
        CALLS.load(Ordering::SeqCst),
        before,
        "and it fails without calling the model — drift is not an excuse to go live"
    );

    let events = events_of(&app, &key, drifted["id"].as_str().unwrap()).await;
    let failure = events
        .iter()
        .find(|e| e["type"] == "run.failed")
        .expect("the run recorded why it failed");
    let why = failure["payload"]["error"].as_str().unwrap_or_default();
    assert!(
        why.contains("drift") && why.contains("score"),
        "and names the drift, at the node that drifted: {why}"
    );

    owner.close().await;
}

/// Start a cassette-mode run and wait for it to settle.
async fn run_cassette(app: &Router, key: &str, cassette: &str, policy: &str) -> Value {
    let (_, run) = call(
        app,
        "POST",
        "/v1/runs",
        key,
        Some(&json!({
            "workflow": "screening",
            "mode": "cassette",
            "cassetteId": cassette,
            "driftPolicy": policy,
        })),
    )
    .await;
    await_end(app, key, run["id"].as_str().expect("id")).await
}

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
    call(
        app,
        "PUT",
        "/v1/workflows/screening/refs/prod",
        key,
        Some(&json!({ "defHash": hash })),
    )
    .await;

    let (_, run) = call(
        app,
        "POST",
        "/v1/runs",
        key,
        Some(&json!({ "workflow": "screening", "input": { "name": "Ada" } })),
    )
    .await;
    await_end(app, key, run["id"].as_str().expect("id")).await
}

async fn await_end(app: &Router, key: &str, id: &str) -> Value {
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

/// A model server that counts every call. What makes "zero external calls" a
/// measurement rather than a hope.
async fn model() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("addr"));

    let app = Router::new().route(
        "/v1/messages",
        post(|_req: AxumRequest| async move {
            CALLS.fetch_add(1, Ordering::SeqCst);
            (
                StatusCode::OK,
                AxumJson(json!({
                    "content": [{ "type": "text", "text": "advance: strong candidate" }],
                    "model": "claude-sonnet-4-5-20260101",
                    "usage": { "input_tokens": 20, "output_tokens": 6 },
                })),
            )
        }),
    );
    tokio::spawn(async move {
        axum::serve(listener, app).await.ok();
    });
    base
}

fn store() -> Arc<PayloadStore> {
    Arc::new(PayloadStore::Fs(trazium_core::payload::FsStore::new(
        std::env::temp_dir().join(format!("trazium-cassette-{}", Uuid::new_v4())),
    )))
}

// One store for the whole test, so the API and the workers share payloads.
static STORE: std::sync::OnceLock<Arc<PayloadStore>> = std::sync::OnceLock::new();

async fn app_of(app_url: &str) -> Router {
    let pool = api::db::connect(app_url);
    let payloads = STORE.get_or_init(store).clone();
    api::router(AppState {
        metrics: Arc::new(api::observe::Metrics::default()),
        pool,
        limits: Arc::new(RateLimiter::per_minute(1_000_000)),
        sources: Arc::new(RateLimiter::per_minute(1_000_000)),
        payloads,
        workos: api::workos::Workos::from_env(),
    })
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

/// The fault matrix: three faults at one node, three visible behaviours.
///
/// Injected at `score`, the model node — so no external call is made in any of
/// them, and the difference is entirely in the workflow's own error path.
#[tokio::test]
async fn faults_produce_three_visible_behaviours() {
    let Ok(admin_url) = std::env::var("TEST_DATABASE_URL") else {
        eprintln!("TEST_DATABASE_URL unset — skipping the database tests");
        return;
    };

    CALLS.store(0, Ordering::SeqCst);
    let model = model().await;
    unsafe { std::env::set_var("TRAZIUM_ALLOW_INTERNAL_BASE_URLS", "1") };
    unsafe {
        std::env::set_var(
            "TRAZIUM_MASTER_KEY",
            trazium_core::crypto::generate_master_key(),
        );
    }

    let db = "trazium_fault_test";
    let (authority, _) = admin_url.rsplit_once('/').expect("url with a database");
    let host = authority
        .rsplit_once('@')
        .map(|(_, h)| h)
        .unwrap_or_else(|| authority.trim_start_matches("postgres://"));
    let owner_url = format!("{authority}/{db}");
    let app_url = format!("postgres://trazium_app:trazium_app@{host}/{db}");

    let admin = PgPool::connect(&admin_url).await.expect("connect admin");
    sqlx::query(&format!("DROP DATABASE IF EXISTS {db} WITH (FORCE)"))
        .execute(&admin)
        .await
        .expect("drop");
    sqlx::query(&format!("CREATE DATABASE {db}"))
        .execute(&admin)
        .await
        .expect("create");
    admin.close().await;
    api::db::migrate(&owner_url).await.expect("migrations");

    let owner = PgPool::connect(&owner_url).await.expect("connect owner");
    let org: Uuid =
        sqlx::query_scalar("INSERT INTO orgs (name, slug) VALUES ('Acme','fault') RETURNING id")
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

    let app = app_of(&app_url).await;
    let (status, body) = call(
        &app,
        "PUT",
        "/v1/secrets/model_key",
        &key,
        Some(&json!({ "env": "prod", "value": KEY })),
    )
    .await;
    assert!(status.is_success(), "{body}");

    trazium_runtime::queue::start(
        &api::db::connect(&app_url),
        &STORE.get_or_init(store).clone(),
        2,
    );

    // Deploy once; every run below is against the same live definition.
    deploy(&app, &key, &definition(&model, "Score {{ input.name }}")).await;

    // The clean baseline, so the faults are read against something that works.
    let clean = run_with(&app, &key, None).await;
    assert_eq!(
        clean["state"], "completed",
        "the workflow works when nothing fails: {clean}"
    );
    // Everything below is a fault run, and a fault replaces the call — so from
    // here the model must never be touched again.
    let before_faults = CALLS.load(Ordering::SeqCst);

    /* timeout and 500: the faulted node fails, and the run fails there. The two
    carry different reasons, because a workflow author debugging one wants to
    know which happened. */
    for (fault, needle) in [("timeout", "timed out"), ("500", "500")] {
        let run = run_with(&app, &key, Some(json!({ "score": fault }))).await;
        assert_eq!(run["state"], "failed", "{fault}: {run}");
        let events = events_of(&app, &key, run["id"].as_str().unwrap()).await;

        assert!(
            events.iter().any(|e| e["type"] == "fault.injected"
                && e["node"] == "score"
                && e["payload"]["fault"] == fault),
            "{fault}: the injection is in the log at the node: {events:?}"
        );
        let failed = events
            .iter()
            .find(|e| e["type"] == "run.failed")
            .expect("a failure");
        assert!(
            failed["payload"]["error"]
                .as_str()
                .unwrap_or_default()
                .contains(needle),
            "{fault}: the reason says what happened: {}",
            failed["payload"]["error"]
        );
        // The node after the fault never ran — the run stopped where it broke.
        assert!(
            !events
                .iter()
                .any(|e| e["type"] == "step.completed" && e["node"] == "check"),
            "{fault}: nothing downstream of the fault ran"
        );
    }

    /* malformed: the node *succeeds* with garbage, and the failure surfaces
    downstream — at `check`, the validate that the malformed output no longer
    satisfies. A different node, and a different lesson: this is the one that
    tests whether the workflow guards its own inputs. */
    let run = run_with(&app, &key, Some(json!({ "score": "malformed" }))).await;
    assert_eq!(run["state"], "failed", "malformed: {run}");
    let events = events_of(&app, &key, run["id"].as_str().unwrap()).await;
    let types: Vec<(&str, &str)> = events
        .iter()
        .map(|e| {
            (
                e["type"].as_str().unwrap_or(""),
                e["node"].as_str().unwrap_or(""),
            )
        })
        .collect();
    assert!(
        events
            .iter()
            .any(|e| e["type"] == "step.completed" && e["node"] == "score"),
        "malformed: the faulted node completed rather than failing: {types:?}"
    );
    let failed = events
        .iter()
        .find(|e| e["type"] == "run.failed")
        .expect("a failure");
    assert_eq!(
        failed["node"], "check",
        "malformed: the failure surfaced at the downstream guard, not at the fault: {failed}"
    );

    // The whole matrix, and not one external call across any of it.
    assert_eq!(
        CALLS.load(Ordering::SeqCst),
        before_faults,
        "a fault replaces the call, so a fault run touches nothing external"
    );

    owner.close().await;
}

/// Deploy a definition and promote it to prod.
async fn deploy(app: &Router, key: &str, definition: &str) {
    let (_, body) = call(
        app,
        "POST",
        "/v1/definitions",
        key,
        Some(&json!(definition)),
    )
    .await;
    let hash = body["defHash"].as_str().expect("hash").to_string();
    call(
        app,
        "PUT",
        "/v1/workflows/screening/refs/prod",
        key,
        Some(&json!({ "defHash": hash })),
    )
    .await;
}

/// Start a run, optionally with faults, and wait for it to settle.
async fn run_with(app: &Router, key: &str, faults: Option<Value>) -> Value {
    let mut body = json!({ "workflow": "screening", "input": { "name": "Ada" } });
    if let Some(faults) = faults {
        body["faults"] = faults;
    }
    let (_, run) = call(app, "POST", "/v1/runs", key, Some(&body)).await;
    await_end(app, key, run["id"].as_str().expect("id")).await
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
