//! Policies (F-110): the rules a workflow runs under, versioned and bound by
//! ref.
//!
//! Three claims, and they are the DoD:
//!
//!   1. **a budget cuts a runaway agent, with an event.** A policy with a small
//!      token ceiling stops an agent that would otherwise spin, and the log
//!      says the policy did it.
//!   2. **the run shows the policy hash it ran under.** Pinned at creation, so
//!      which rules governed a run is answerable from the run.
//!   3. **the policy changes via its ref, without touching the workflow.** Bind
//!      a looser policy and the next run picks it up; the workflow's own version
//!      is untouched.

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

const TEST_DB: &str = "trazium_policy_test";
const KEY: &str = "sk-test-policy";
static CALLS: AtomicUsize = AtomicUsize::new(0);

fn workflow(base: &str) -> String {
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
      prompt: "Work forever."
      max_iterations: 100
      budget_tokens: 0
  - id: step
    type: logic.merge
    config: {{ description: a tool }}
edges:
  - {{ from: inbound, to: agent }}
  - {{ from: agent, to: step }}
"#
    )
}

const TIGHT: &str = r#"
version: 1
kind: policy
name: cheap
budget:
  max_tokens: 120
allowed_tools: [step]
on_violation: block
"#;

const LOOSE: &str = r#"
version: 1
kind: policy
name: generous
budget:
  max_tokens: 100000
allowed_tools: [step]
on_violation: block
"#;

#[tokio::test]
async fn a_policy_cuts_a_runaway_agent_and_the_run_shows_which_one() {
    let Ok(admin_url) = std::env::var("TEST_DATABASE_URL") else {
        eprintln!("TEST_DATABASE_URL unset — skipping the database tests");
        return;
    };

    CALLS.store(0, Ordering::SeqCst);
    let model = spinning_model().await;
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
        sqlx::query_scalar("INSERT INTO orgs (name, slug) VALUES ('Acme','policy') RETURNING id")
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
        std::env::temp_dir().join(format!("trazium-policy-{}", Uuid::new_v4())),
    )));
    let pool = api::db::connect(&app_url);
    let app = router(&pool, store.clone());
    trazium_runtime::queue::start(&pool, &store, 2);

    let (status, body) = call(
        &app,
        "PUT",
        "/v1/secrets/model_key",
        &key,
        Some(&json!({ "env": "prod", "value": KEY })),
    )
    .await;
    assert!(status.is_success(), "{body}");

    // Deploy the workflow.
    let (_, def) = call(
        &app,
        "POST",
        "/v1/definitions",
        &key,
        Some(&json!(workflow(&model))),
    )
    .await;
    let def_hash = def["defHash"].as_str().expect("hash").to_string();
    call(
        &app,
        "PUT",
        "/v1/workflows/screening/refs/prod",
        &key,
        Some(&json!({ "defHash": def_hash })),
    )
    .await;

    // Push the tight policy and bind it — a definition like any other.
    let (status, tight) = call(&app, "POST", "/v1/definitions", &key, Some(&json!(TIGHT))).await;
    assert_eq!(status, StatusCode::CREATED, "{tight}");
    let tight_hash = tight["defHash"].as_str().expect("hash").to_string();
    let (status, bound) = call(
        &app,
        "PUT",
        "/v1/workflows/screening/policies/prod",
        &key,
        Some(&json!({ "policyHash": tight_hash })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{bound}");

    // ------------------------------------- 1 & 2. the budget cuts, with a hash
    let run = deploy_and_run(&app, &key).await;
    assert_eq!(
        run["state"], "failed",
        "the policy stopped the runaway agent: {run}"
    );
    assert_eq!(
        run["policyHash"], tight_hash,
        "and the run shows exactly which policy governed it"
    );

    let events = events_of(&app, &key, run["id"].as_str().unwrap()).await;
    let violation = events
        .iter()
        .find(|e| e["type"] == "policy.violation")
        .expect("the log says the policy did it");
    assert_eq!(violation["payload"]["rule"], "budget.tokens");
    assert!(
        violation["payload"]["detail"]
            .as_str()
            .unwrap_or_default()
            .contains("120"),
        "and what the ceiling was: {}",
        violation["payload"]["detail"]
    );
    /* It was cut early, not at the node's own 100-iteration bound: a handful of
    turns, not a hundred. The policy is the tighter ceiling and it wins. */
    let turns = events
        .iter()
        .filter(|e| e["type"] == "agent.decision")
        .count();
    assert!(
        turns < 10,
        "the policy cut before the node's own budget: {turns} turns"
    );

    // ------------------------------------- 3. change the policy via its ref
    /* A looser policy, bound in place of the tight one. The workflow's own
    definition is not touched — only the policy ref moves. */
    let (_, loose) = call(&app, "POST", "/v1/definitions", &key, Some(&json!(LOOSE))).await;
    let loose_hash = loose["defHash"].as_str().expect("hash").to_string();
    assert_ne!(
        loose_hash, tight_hash,
        "a different budget is a different policy"
    );

    let (status, _) = call(
        &app,
        "PUT",
        "/v1/workflows/screening/policies/prod",
        &key,
        Some(&json!({ "policyHash": loose_hash })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // The workflow's version is unchanged — the run still pins the same def.
    let run2 = deploy_and_run(&app, &key).await;
    assert_eq!(run2["defHash"], def_hash, "the workflow was not touched");
    assert_eq!(
        run2["policyHash"], loose_hash,
        "the next run runs under the new policy, bound by ref alone"
    );
    /* Under the loose budget the agent runs to its own iteration limit instead
    of being cut by the policy — a different outcome from the same workflow,
    achieved without redeploying it. */
    let events = events_of(&app, &key, run2["id"].as_str().unwrap()).await;
    assert!(
        !events.iter().any(|e| e["type"] == "policy.violation"),
        "the loose policy does not cut it"
    );

    // The binding is visible for a Policies tab to read.
    let (_, bindings) = call(&app, "GET", "/v1/workflows/screening/policies", &key, None).await;
    assert_eq!(bindings[0]["policyHash"], loose_hash);
    assert_eq!(
        bindings[0]["previousHash"], tight_hash,
        "and where it came from"
    );

    owner.close().await;
}

async fn deploy_and_run(app: &Router, key: &str) -> Value {
    let (_, run) = call(
        app,
        "POST",
        "/v1/runs",
        key,
        Some(&json!({ "workflow": "screening", "input": {} })),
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

/// A model that always asks for the tool: it never answers, so the loop only
/// ends when something stops it. Each turn reports 60 tokens, so a 120-token
/// policy budget is crossed on the second turn.
async fn spinning_model() -> String {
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
                    "content": [
                        { "type": "text", "text": "again" },
                        { "type": "tool_use", "id": "u", "name": "step", "input": {} },
                    ],
                    "model": "claude-sonnet-4-5-20260101",
                    "usage": { "input_tokens": 50, "output_tokens": 10 },
                })),
            )
        }),
    );
    tokio::spawn(async move {
        axum::serve(listener, app).await.ok();
    });
    base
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
