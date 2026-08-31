//! A model node, end to end: the same workflow against three providers, with
//! the customer's own key, and everything the call cost in the log.
//!
//!   1. one definition runs against Anthropic's wire format and OpenAI's, with
//!      nothing changing but `provider` and `model`;
//!   2. the prompt is rendered from the step's input, and both the prompt and
//!      the response are in the chain — an audit that cannot show what was
//!      asked is not an audit;
//!   3. `llm.called` records the model the provider *answered with*, hashes,
//!      tokens and latency;
//!   4. a structured response is validated against the definition's schema, and
//!      one that does not match fails the step rather than travelling on;
//!   5. a missing credential fails the run with a sentence, not a panic.
//!
//! The providers are real HTTP servers speaking the two real shapes. What is
//! exercised is the request the engine actually sends — the header, the body,
//! the field each format puts the answer in.

use std::sync::Arc;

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

const TEST_DB: &str = "trazium_llm_test";
const KEY: &str = "sk-test-the-customers-own-key";

/// The workflow, with `{provider}` and `{model}` swapped per case. Everything
/// else — the prompt, the schema, the credential reference — is identical,
/// which is the DoD's "same workflow, three providers".
fn screening(provider: &str, model: &str, base: &str) -> String {
    format!(
        r#"
version: 1
name: screening
nodes:
  - id: inbound
    type: trigger.webhook
  - id: score
    type: model.llm
    config:
      provider: {provider}
      model: {model}
      base_url: {base}
      credentials: "{{{{secrets.model_key}}}}"
      system: You score candidates.
      prompt: "Score {{{{ candidate.name }}}} for {{{{ role }}}}."
      max_tokens: 256
      schema:
        type: object
        required: [score, reason]
        properties:
          score: {{ type: number }}
          reason: {{ type: string }}
edges:
  - {{ from: inbound, to: score }}
"#
    )
}

#[tokio::test]
async fn one_workflow_three_providers_and_the_whole_call_in_the_log() {
    let Ok(admin_url) = std::env::var("TEST_DATABASE_URL") else {
        eprintln!("TEST_DATABASE_URL unset — skipping the database tests");
        return;
    };

    // ------------------------------------------------- the two wire formats
    let anthropic = provider_server(true).await;
    let openai = provider_server(false).await;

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
        sqlx::query_scalar("INSERT INTO orgs (name, slug) VALUES ('Acme','llm') RETURNING id")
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
        std::env::temp_dir().join(format!("trazium-llm-{}", Uuid::new_v4())),
    )));
    let pool = api::db::connect(&app_url);
    let app = router(&pool, store.clone());
    trazium_runtime::queue::start(&pool, &store, 2);

    // ------------------------------------------------- 5. no credential yet
    /* Since F-034 this fails at the promotion rather than in the run: a
    definition naming a key the environment does not have is refused while
    somebody is looking at the screen that promoted it, which is a better
    failure than one discovered three hours in. */
    let (status, body) = call(
        &app,
        "POST",
        "/v1/definitions",
        &key,
        Some(&json!(screening(
            "anthropic",
            "claude-sonnet-4-5",
            &anthropic
        ))),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let hash = body["defHash"].as_str().expect("hash").to_string();

    let (status, body) = call(
        &app,
        "PUT",
        "/v1/workflows/screening/refs/prod",
        &key,
        Some(&json!({ "defHash": hash })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(
        body["message"]
            .as_str()
            .unwrap_or_default()
            .contains("`model_key`"),
        "and says which key is missing: {body}"
    );

    // The customer's key, stored the way F-030 stores it.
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

    // ----------------------------------------- 1 & 2 & 3. Anthropic's shape
    let run = deploy_and_run(
        &app,
        &key,
        &screening("anthropic", "claude-sonnet-4-5", &anthropic),
    )
    .await;
    assert_eq!(run["state"], "completed", "{run}");

    let events = events_of(&app, &key, run["id"].as_str().unwrap()).await;
    let called = events
        .iter()
        .find(|e| e["type"] == "llm.called")
        .expect("a model call is an event of its own");

    assert_eq!(called["payload"]["provider"], "anthropic");
    assert_eq!(
        called["payload"]["model"], "claude-sonnet-4-5-20260101",
        "the model the provider answered with, not the alias that was asked for"
    );
    assert_eq!(called["payload"]["input_tokens"], 11);
    assert_eq!(called["payload"]["output_tokens"], 7);
    assert!(
        called["payload"]["latency_ms"].as_i64().is_some(),
        "and how long it took: {called}"
    );
    assert_eq!(
        called["payload"]["prompt_hash"].as_str().map(str::len),
        Some(64),
        "hashes, so an auditor can tie the event to the payload without reading either"
    );

    let step = events
        .iter()
        .find(|e| e["type"] == "step.completed" && e["node"] == "score")
        .expect("the step itself");
    assert_eq!(
        step["payload"]["output"]["prompt"], "Score Ada for platform engineer.",
        "the prompt is rendered from the step's input and kept whole: {step}"
    );
    assert!(
        step["payload"]["output"]["response"]
            .as_str()
            .unwrap_or_default()
            .contains("91"),
        "and so is the response: {step}"
    );

    // 4. The structured output, parsed and checked against the schema.
    assert_eq!(step["payload"]["output"]["output"]["score"], 91);
    assert_eq!(
        step["payload"]["output"]["output"]["reason"],
        "ships things"
    );

    // ------------------------------------------------- 1. OpenAI's shape
    let run = deploy_and_run(&app, &key, &screening("openai", "gpt-5", &openai)).await;
    assert_eq!(
        run["state"], "completed",
        "the same definition, one field different: {run}"
    );
    let events = events_of(&app, &key, run["id"].as_str().unwrap()).await;
    let called = events
        .iter()
        .find(|e| e["type"] == "llm.called")
        .expect("a call");
    assert_eq!(called["payload"]["provider"], "openai");
    assert_eq!(called["payload"]["model"], "gpt-5-2026-01-01");
    assert_eq!(
        called["payload"]["input_tokens"], 11,
        "usage is read from whichever field this format puts it in"
    );

    // ------------------------------ a customer's own gateway is a third one
    /* Nothing about a provider is compiled in except its wire format, so
    pointing `base_url` at something else is the whole of "bring your own
    gateway" (F-117). Here that is the OpenAI stub under another name. */
    let run = deploy_and_run(&app, &key, &screening("groq", "llama-4", &openai)).await;
    assert_eq!(run["state"], "completed", "{run}");

    // ------------------------------------------- 4. a response of the wrong shape
    let run = deploy_and_run(
        &app,
        &key,
        &screening("openai", "gpt-5-unstructured", &openai),
    )
    .await;
    assert_eq!(run["state"], "failed", "{run}");
    let why = failure(&app, &key, run["id"].as_str().unwrap()).await;
    assert!(
        why.contains("does not match the schema") || why.contains("not JSON"),
        "a promise about shape that is not kept fails the step: {why}"
    );

    owner.close().await;
}

/// A provider that answers in one of the two real shapes, and only to the
/// customer's key.
async fn provider_server(anthropic: bool) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("addr"));

    let route = if anthropic {
        "/v1/messages"
    } else {
        "/v1/chat/completions"
    };
    let app = Router::new().route(
        route,
        post(move |req: AxumRequest| async move {
            let authorised = if anthropic {
                req.headers().get("x-api-key").and_then(|v| v.to_str().ok()) == Some(KEY)
            } else {
                req.headers()
                    .get("authorization")
                    .and_then(|v| v.to_str().ok())
                    == Some(&format!("Bearer {KEY}") as &str)
            };
            if !authorised {
                return (
                    StatusCode::UNAUTHORIZED,
                    AxumJson(json!({ "error": "who are you" })),
                );
            }

            let body = axum::body::to_bytes(req.into_body(), 1 << 20)
                .await
                .unwrap_or_default();
            let sent: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
            let model = sent["model"].as_str().unwrap_or_default().to_string();

            // One model that answers with prose, so the schema check has
            // something to catch.
            let answer = if model.contains("unstructured") {
                "I would rather describe them in words.".to_string()
            } else {
                r#"{"score": 91, "reason": "ships things"}"#.to_string()
            };

            let payload = if anthropic {
                json!({
                    "content": [{ "type": "text", "text": answer }],
                    // Deliberately not what was asked for: a provider answers
                    // with the version it actually ran.
                    "model": format!("{model}-20260101"),
                    "usage": { "input_tokens": 11, "output_tokens": 7 },
                })
            } else {
                json!({
                    "choices": [{ "message": { "content": answer } }],
                    "model": format!("{model}-2026-01-01"),
                    "usage": { "prompt_tokens": 11, "completion_tokens": 7 },
                })
            };
            (StatusCode::OK, AxumJson(payload))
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
            "input": { "candidate": { "name": "Ada" }, "role": "platform engineer" },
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

    /* A definition arrives as YAML — as a string in the JSON here, unwrapped —
    and everything else as JSON, which is how a customer's client sends
    them. */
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
