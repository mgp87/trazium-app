//! Suites (F-102): a file of cases, run against a live server, failing loudly.
//!
//! The DoD is a CI story: a pull request that breaks a workflow turns the check
//! red with a readable report. This proves the mechanism under that — a suite
//! run against a real server returns a non-zero verdict when a case does not
//! get what it expected, and a green one when every case does.
//!
//! It binds the API to a real TCP port and drives the CLI's own `suite::run`
//! against it, because the exit code is the contract and the only honest way to
//! test an exit code is to produce one the way CI will.

use std::sync::Arc;

use api::auth::{AppState, RateLimiter, mint};
use axum::{
    Json as AxumJson, Router, extract::Request as AxumRequest, http::StatusCode, routing::post,
};
use serde_json::json;
use sqlx::PgPool;
use trazium_cli::{Client, Config, suite};
use trazium_core::payload::PayloadStore;
use uuid::Uuid;

const TEST_DB: &str = "trazium_suite_test";

fn definition(base: &str) -> String {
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
      prompt: "Score {{{{ input.name }}}}"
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
async fn a_suite_passes_clean_and_fails_a_broken_expectation() {
    let Ok(admin_url) = std::env::var("TEST_DATABASE_URL") else {
        eprintln!("TEST_DATABASE_URL unset — skipping the database tests");
        return;
    };

    unsafe { std::env::set_var("TRAZIUM_ALLOW_INTERNAL_BASE_URLS", "1") };
    unsafe {
        std::env::set_var(
            "TRAZIUM_MASTER_KEY",
            trazium_core::crypto::generate_master_key(),
        );
    }
    let model = model().await;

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
        sqlx::query_scalar("INSERT INTO orgs (name, slug) VALUES ('Acme','suite') RETURNING id")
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
    let secret = seed_key(&owner, org, &["read", "write", "deploy", "admin"]).await;

    let store = Arc::new(PayloadStore::Fs(trazium_core::payload::FsStore::new(
        std::env::temp_dir().join(format!("trazium-suite-{}", Uuid::new_v4())),
    )));
    let pool = api::db::connect(&app_url);
    let app = api::router(AppState {
        metrics: Arc::new(api::observe::Metrics::default()),
        pool: pool.clone(),
        limits: Arc::new(RateLimiter::per_minute(1_000_000)),
        sources: Arc::new(RateLimiter::per_minute(1_000_000)),
        payloads: store.clone(),
        workos: api::workos::Workos::from_env(),
    });
    trazium_runtime::queue::start(&pool, &store, 2);

    // A real server on a real port, so the CLI talks to it exactly as it would
    // in CI — over HTTP, with a token, through the whole stack.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("addr"));
    tokio::spawn(async move {
        axum::serve(listener, app).await.ok();
    });

    let client = Client::new(Config {
        api: base.clone(),
        token: secret,
    });

    // The model's key, and the definition, both via the client.
    client
        .set_secret("model_key", "prod", "sk-suite")
        .await
        .expect("secret");
    let def = client.push(&definition(&model)).await.expect("push");
    let hash = def["defHash"].as_str().expect("hash");
    client
        .promote("screening", "prod", hash)
        .await
        .expect("promote");

    // A green suite: three cases, each getting what it expects.
    let green = "\
suite: screening
cases:
  - name: clean run completes
    workflow: screening
    input: { name: Ada }
    expect: { state: completed }
  - name: a model timeout fails at the model
    workflow: screening
    faults: { score: timeout }
    expect: { state: failed, at: score }
  - name: a malformed answer is caught downstream
    workflow: screening
    faults: { score: malformed }
    expect: { state: failed, at: check }
";
    let dir = std::env::temp_dir().join(format!("trazium-suite-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).expect("dir");
    let green_path = dir.join("green.yaml");
    std::fs::write(&green_path, green).expect("write");

    let ok = suite::run(&client, &green_path).await.expect("ran");
    assert!(ok, "a suite whose expectations all hold passes");

    // A red suite: the same clean run, but the case wrongly expects it to fail
    // at `score`. This is the broken PR — the workflow is fine and the test is
    // wrong, or the workflow changed and no longer fails where it did; either
    // way the suite must go red.
    let red = "\
cases:
  - name: this expectation is wrong
    workflow: screening
    input: { name: Ada }
    expect: { state: failed, at: score }
";
    let red_path = dir.join("red.yaml");
    std::fs::write(&red_path, red).expect("write");

    let ok = suite::run(&client, &red_path).await.expect("ran");
    assert!(!ok, "a suite with an expectation that does not hold fails");

    owner.close().await;
}

/// A model that always answers the same, so the clean case is deterministic.
async fn model() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("addr"));
    let app = Router::new().route(
        "/v1/messages",
        post(|_req: AxumRequest| async move {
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
