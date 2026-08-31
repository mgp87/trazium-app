//! An agent that reaches for a tool, gets an answer, and finishes.
//!
//!   1. a three-hop task: ask, call a tool, call another, answer;
//!   2. every turn is an `agent.decision` event naming the tool and hashing its
//!      arguments, so "why did it call that?" is answerable by somebody who was
//!      not there;
//!   3. a budget that runs out stops the run cleanly, with a sentence saying
//!      which bound was reached;
//!   4. the tools are the nodes the agent points at, and a model asking for
//!      anything else is refused.
//!
//! The model is a real HTTP server that plays a scripted agent: two tool calls,
//! then an answer. Scripted rather than random, because what is being tested is
//! the loop — the history it accumulates, the events it writes, the bounds it
//! honours — not whether a model is clever.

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

const TEST_DB: &str = "trazium_agent_test";
const KEY: &str = "sk-test-agent";

fn definition(base: &str, budget: i64) -> String {
    format!(
        r#"
version: 1
name: screening
nodes:
  - id: inbound
    type: trigger.manual
  - id: agent
    type: model.agent
    config:
      provider: anthropic
      model: claude-sonnet-4-5
      base_url: {base}
      credentials: "{{{{secrets.model_key}}}}"
      prompt: "Should we advance {{{{ candidate.name }}}}?"
      max_iterations: 5
      budget_tokens: {budget}
  - id: lookup
    type: logic.merge
    config:
      description: Look up a candidate's record
      input_schema:
        type: object
        properties:
          name: {{ type: string }}
  - id: rubric
    type: logic.merge
    config:
      description: Fetch the scoring rubric
edges:
  - {{ from: inbound, to: agent }}
  - {{ from: agent, to: lookup }}
  - {{ from: agent, to: rubric }}
"#
    )
}

#[tokio::test]
async fn an_agent_reaches_for_its_tools_and_every_turn_is_evidence() {
    let Ok(admin_url) = std::env::var("TEST_DATABASE_URL") else {
        eprintln!("TEST_DATABASE_URL unset — skipping the database tests");
        return;
    };

    let model = scripted_model().await;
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
        sqlx::query_scalar("INSERT INTO orgs (name, slug) VALUES ('Acme','agent') RETURNING id")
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
        std::env::temp_dir().join(format!("trazium-agent-{}", Uuid::new_v4())),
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
            "name": "model_key", "provider": "anthropic", "env": "prod",
            "value": KEY, "skipValidation": true,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");

    // -------------------------------------------- 1 & 2. three hops, recorded
    let run = deploy_and_run(&app, &key, &definition(&model, 100_000)).await;
    assert_eq!(run["state"], "completed", "{run}");

    let events = events_of(&app, &key, run["id"].as_str().unwrap()).await;
    let decisions: Vec<&Value> = events
        .iter()
        .filter(|e| e["type"] == "agent.decision")
        .collect();

    assert_eq!(
        decisions.len(),
        3,
        "two tool calls and the answer, one event each: {decisions:?}"
    );
    assert_eq!(decisions[0]["payload"]["tool"], "lookup");
    assert_eq!(decisions[0]["payload"]["iteration"], 1);
    assert!(
        decisions[0]["payload"]["rationale"]
            .as_str()
            .unwrap_or_default()
            .contains("record"),
        "what it said on the way to deciding: {:?}",
        decisions[0]
    );
    assert_eq!(
        decisions[0]["payload"]["args_hash"].as_str().map(str::len),
        Some(64),
        "arguments are hashed, not written: they carry a customer's data"
    );

    assert_eq!(decisions[1]["payload"]["tool"], "rubric");
    assert!(
        decisions[2]["payload"]["tool"].is_null(),
        "the last turn answers rather than reaching: {:?}",
        decisions[2]
    );

    /* Spend only goes up, and the last event says what the whole thing cost —
    which is the number a customer is billed for. */
    let spent: Vec<i64> = decisions
        .iter()
        .filter_map(|d| d["payload"]["tokens_spent"].as_i64())
        .collect();
    assert!(spent.windows(2).all(|w| w[1] > w[0]), "{spent:?}");

    let step = events
        .iter()
        .find(|e| e["type"] == "step.completed" && e["node"] == "agent")
        .expect("the agent step");
    assert_eq!(step["payload"]["output"]["iterations"], 3);
    assert_eq!(
        step["payload"]["output"]["transcript"]
            .as_array()
            .map(Vec::len),
        Some(3),
        "the whole conversation is in the step, not only its summary"
    );
    assert!(
        step["payload"]["output"]["answer"]
            .as_str()
            .unwrap_or_default()
            .contains("advance"),
        "{step}"
    );

    // ------------------------------------------------------- 3. the budget
    /* Ten tokens: the first turn already costs more, so the loop stops at the
    second check rather than running to its iteration limit. */
    let run = deploy_and_run(&app, &key, &definition(&model, 10)).await;
    assert_eq!(run["state"], "failed", "{run}");
    let why = failure(&app, &key, run["id"].as_str().unwrap()).await;
    assert!(
        why.contains("budget is 10"),
        "a budget that runs out says so, and says what it was: {why}"
    );
    assert!(
        why.contains("turns recorded"),
        "and how far it got before stopping: {why}"
    );

    owner.close().await;
}

/// A model that plays the same agent every time: look the candidate up, fetch
/// the rubric, answer. Scripted per conversation length, because what is under
/// test is the loop rather than the model.
async fn scripted_model() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("addr"));
    let turns = Arc::new(AtomicUsize::new(0));

    let app = Router::new().route(
        "/v1/messages",
        post(move |req: AxumRequest| {
            let turns = turns.clone();
            async move {
                if req.headers().get("x-api-key").and_then(|v| v.to_str().ok()) != Some(KEY) {
                    return (
                        StatusCode::UNAUTHORIZED,
                        AxumJson(json!({ "error": "who are you" })),
                    );
                }

                let body = axum::body::to_bytes(req.into_body(), 1 << 20)
                    .await
                    .unwrap_or_default();
                let sent: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);

                /* The tools the engine offered. A model cannot ask for what it
                was not given, and asserting that here is how the test knows
                the definition's edges reached the provider. */
                let offered: Vec<String> = sent["tools"]
                    .as_array()
                    .map(|ts| {
                        ts.iter()
                            .filter_map(|t| t["name"].as_str().map(str::to_string))
                            .collect()
                    })
                    .unwrap_or_default();
                assert_eq!(offered, vec!["lookup", "rubric"], "the agent's own edges");

                let content = match turns.fetch_add(1, Ordering::SeqCst) % 3 {
                    0 => json!([
                        { "type": "text", "text": "I should read her record first." },
                        { "type": "tool_use", "id": "u1", "name": "lookup",
                          "input": { "name": "Ada" } },
                    ]),
                    1 => json!([
                        { "type": "text", "text": "Now the rubric." },
                        { "type": "tool_use", "id": "u2", "name": "rubric", "input": {} },
                    ]),
                    _ => json!([
                        { "type": "text", "text": "She scores 91; advance her." },
                    ]),
                };

                (
                    StatusCode::OK,
                    AxumJson(json!({
                        "content": content,
                        "model": "claude-sonnet-4-5-20260101",
                        "usage": { "input_tokens": 30, "output_tokens": 12 },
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
        Some(&json!({
            "workflow": "screening",
            "input": { "candidate": { "name": "Ada" } },
        })),
    )
    .await;

    let id = run["id"].as_str().expect("id").to_string();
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

async fn failure(app: &Router, key: &str, id: &str) -> String {
    events_of(app, key, id)
        .await
        .into_iter()
        .find(|e| e["type"] == "step.failed" || e["type"] == "run.failed")
        .map(|e| {
            e["payload"]["error"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .unwrap_or_default()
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
