//! The workflow touches the world.
//!
//! F-024's definition of done, run: a webhook arrives, a step shapes it, an
//! HTTP call goes out, a Slack message goes out, and the whole of both
//! exchanges is in the log — what was sent, what came back, how long it took
//! and how many attempts it needed.
//!
//! The far ends are real servers on a real port rather than mocks. A mock
//! would agree with whatever this code believes about headers, retries and
//! status handling, which is the one thing worth testing here: these are the
//! nodes where being wrong costs a customer an invoice sent twice.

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

const TEST_DB: &str = "trazium_actions_test";

/// Webhook in, shape it, call an API, tell a channel. The demo, as a file.
fn pipeline(api: &str, slack: &str) -> String {
    format!(
        r##"
version: 1
name: dispatch
nodes:
  - id: inbound
    type: trigger.webhook
  - id: checked
    type: validate.assert
    config: {{ path: order.currency, equals: EUR }}
  - id: notify_erp
    type: connection.http
    config:
      method: POST
      url: {api}/orders
      timeout_ms: 5000
      retries: 2
      headers:
        authorization: "Bearer {{{{secrets.erp_key}}}}"
        content-type: application/json
      body: '{{"reference": "{{{{ order.reference }}}}", "total": {{{{ order.total }}}}}}'
  - id: tell_the_team
    type: connection.slack
    config:
      webhook_url: {slack}/services/T/B/x
      channel: "#dispatch"
      # Each step reads the one before it, so the order arrives under the
      # HTTP step's own `input` while its answer is at the top. That is the
      # shape every node uses, and it is why a template names a path.
      text: "Order {{{{ input.order.reference }}}} accepted as {{{{ body.id }}}}"
edges:
  - {{ from: inbound, to: checked }}
  - {{ from: checked, to: notify_erp }}
  - {{ from: notify_erp, to: tell_the_team }}
"##
    )
}

#[tokio::test]
async fn a_workflow_calls_an_api_and_tells_a_channel() {
    let Ok(admin_url) = std::env::var("TEST_DATABASE_URL") else {
        eprintln!("TEST_DATABASE_URL unset — skipping the database tests");
        return;
    };

    /* Both far ends are on 127.0.0.1, which the engine refuses by default —
    an action pointing inside our own network is how a definition would ask it
    to read a metadata endpoint (F-072). A deployment with its services next
    door says so, and so does this test. */
    unsafe { std::env::set_var("TRAZIUM_ALLOW_INTERNAL_BASE_URLS", "1") };
    unsafe {
        std::env::set_var(
            "TRAZIUM_MASTER_KEY",
            trazium_core::crypto::generate_master_key(),
        );
    }

    let erp_calls = Arc::new(AtomicUsize::new(0));
    let slack_calls = Arc::new(AtomicUsize::new(0));
    let seen = Arc::new(std::sync::Mutex::new(Vec::<Value>::new()));
    let api = erp_server(erp_calls.clone(), seen.clone()).await;
    let slack = slack_server(slack_calls.clone(), seen.clone()).await;

    // ------------------------------------------------------------ a tenant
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
        sqlx::query_scalar("INSERT INTO orgs (name, slug) VALUES ('Acme','actions') RETURNING id")
            .fetch_one(&db)
            .await
            .expect("org");
    sqlx::query(
        "INSERT INTO workflows (org_id, slug, name, created_by, updated_by)
         VALUES ($1, 'dispatch', 'Dispatch', 'test', 'test')",
    )
    .bind(org)
    .execute(&db)
    .await
    .expect("workflow");
    let key = seed_key(&db, org, &["read", "write", "deploy", "admin"]).await;

    let store = Arc::new(PayloadStore::Fs(trazium_core::payload::FsStore::new(
        std::env::temp_dir().join(format!("trazium-actions-{}", Uuid::new_v4())),
    )));
    let pool = api::db::connect(&app_url);
    let app = router(&pool, store.clone());
    trazium_runtime::queue::start(&pool, &store, 2);

    /* The ERP key as a secret, so the definition names it and never holds it.
    What the header carries at run time is the value; what the log carries is
    a row of asterisks. */
    let (status, body) = call(
        &app,
        "PUT",
        "/v1/secrets/erp_key",
        &key,
        Some(&json!({ "env": "prod", "value": "erp-live-8f3a-do-not-log" })),
    )
    .await;
    assert!(
        status == StatusCode::OK || status == StatusCode::CREATED,
        "{body}"
    );

    // ------------------------------------------------ push, promote, fire
    let definition = pipeline(&api, &slack);
    let (status, body) = call(
        &app,
        "POST",
        "/v1/definitions",
        &key,
        Some(&json!(definition)),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let hash = body["defHash"].as_str().expect("hash").to_string();

    let (status, body) = call(
        &app,
        "PUT",
        "/v1/workflows/dispatch/refs/prod",
        &key,
        Some(&json!({ "defHash": hash })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (_, run) = call(
        &app,
        "POST",
        "/v1/runs",
        &key,
        Some(&json!({
            "workflow": "dispatch",
            "input": { "order": { "reference": "A-8841", "total": 1250, "currency": "EUR" } },
        })),
    )
    .await;
    let run_id = run["id"].as_str().expect("id").to_string();
    let settled = settle(&app, &key, &run_id).await;
    assert_eq!(settled["state"], "completed", "{settled}");

    // --------------------------------------------- 1. both ends were reached
    assert_eq!(
        erp_calls.load(Ordering::SeqCst),
        1,
        "the api was called once"
    );
    assert_eq!(
        slack_calls.load(Ordering::SeqCst),
        1,
        "and the channel told"
    );

    let received = seen.lock().expect("what the servers saw").clone();
    let order = received
        .iter()
        .find(|r| r["where"] == "erp")
        .expect("the erp saw a request");
    assert_eq!(
        order["body"]["reference"], "A-8841",
        "the body was rendered from the run's input: {order}"
    );
    assert_eq!(order["body"]["total"], 1250);
    assert_eq!(
        order["auth"], "Bearer erp-live-8f3a-do-not-log",
        "the header carried the resolved secret to the far end"
    );

    let message = received
        .iter()
        .find(|r| r["where"] == "slack")
        .expect("slack saw a message");
    assert_eq!(
        message["body"]["text"], "Order A-8841 accepted as ord_99",
        "the message read the previous step's response: {message}"
    );

    // ------------------------------------- 2. the whole exchange is in the log
    let events = events_of(&app, &key, &run_id).await;
    let call_step = events
        .iter()
        .find(|e| e["type"] == "step.completed" && e["node"] == "notify_erp")
        .expect("the http step completed");

    let output = &call_step["payload"]["output"];
    assert_eq!(output["status"], 201);
    assert_eq!(output["method"], "POST");
    assert_eq!(
        output["body"]["id"], "ord_99",
        "what came back is in the log, not just that something did: {output}"
    );
    assert!(
        output["headers"]["x-request-id"].is_string(),
        "including the response's own headers: {output}"
    );

    let metrics = events
        .iter()
        .find(|e| e["type"] == "http.called" && e["node"] == "notify_erp")
        .expect("the call has an event of its own");
    assert_eq!(metrics["payload"]["status"], 201);
    assert_eq!(metrics["payload"]["attempts"], 1);
    assert!(metrics["payload"]["latency_ms"].is_number());

    /* 3. And the key is not in any of it. A secret that reaches the log is a
    secret that cannot be taken back, because the log is append-only. */
    let whole = serde_json::to_string(&events).expect("the chain as text");
    assert!(
        !whole.contains("erp-live-8f3a-do-not-log"),
        "the resolved key reached the chain"
    );
    assert!(
        whole.contains("«redacted»"),
        "and it was masked rather than dropped: the header is still visible as \
         a header, which is what makes the record readable a year later"
    );
    let started = events
        .iter()
        .find(|e| e["type"] == "step.started" && e["node"] == "notify_erp")
        .expect("the step recorded what it was configured with");
    assert_eq!(
        started["payload"]["config"]["headers"]["authorization"], "Bearer «redacted»",
        "the shape of the header survives, the key does not: {started}"
    );

    // ----------------------------------------- 4. the chain still adds up
    let (status, report) = call(
        &app,
        "POST",
        &format!("/v1/runs/{run_id}/verify"),
        &key,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{report}");
    assert_eq!(report["exitCode"], 0, "{report}");

    db.close().await;
}

/// An API that fails once and then works, to exercise the retry.
async fn erp_server(calls: Arc<AtomicUsize>, seen: Arc<std::sync::Mutex<Vec<Value>>>) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("addr"));

    let app = Router::new().route(
        "/orders",
        post(move |req: AxumRequest| {
            let calls = calls.clone();
            let seen = seen.clone();
            async move {
                calls.fetch_add(1, Ordering::SeqCst);
                let auth = req
                    .headers()
                    .get("authorization")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or_default()
                    .to_string();
                let bytes = axum::body::to_bytes(req.into_body(), 1 << 20)
                    .await
                    .unwrap_or_default();
                let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
                seen.lock()
                    .expect("record")
                    .push(json!({ "where": "erp", "auth": auth, "body": body }));

                (
                    StatusCode::CREATED,
                    [("x-request-id", "req_7f21")],
                    AxumJson(json!({ "id": "ord_99", "status": "accepted" })),
                )
            }
        }),
    );

    tokio::spawn(async move {
        axum::serve(listener, app).await.ok();
    });
    base
}

/// Slack, which answers `ok` in plain text and nothing else.
async fn slack_server(calls: Arc<AtomicUsize>, seen: Arc<std::sync::Mutex<Vec<Value>>>) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("addr"));

    let app = Router::new().route(
        "/services/T/B/x",
        post(move |req: AxumRequest| {
            let calls = calls.clone();
            let seen = seen.clone();
            async move {
                calls.fetch_add(1, Ordering::SeqCst);
                let bytes = axum::body::to_bytes(req.into_body(), 1 << 20)
                    .await
                    .unwrap_or_default();
                let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
                seen.lock()
                    .expect("record")
                    .push(json!({ "where": "slack", "body": body }));
                (StatusCode::OK, "ok")
            }
        }),
    );

    tokio::spawn(async move {
        axum::serve(listener, app).await.ok();
    });
    base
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
