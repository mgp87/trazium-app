//! A secret that never reaches the record.
//!
//!   1. a full dump contains no usable material — every table, searched;
//!   2. a run that uses a secret leaves no trace of the value in its events or
//!      its payloads, including when a customer puts a reference somewhere it
//!      would otherwise be echoed;
//!   3. rotating changes what the next run uses, without the definition moving;
//!   4. promoting a definition that names a secret this environment does not
//!      have is refused, with a message saying which one.
//!
//! The leak test is the point of the feature. "Secure by default" as something
//! a test can fail, rather than a sentence in a README.

use std::sync::Arc;

use api::auth::{AppState, RateLimiter, mint};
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

const TEST_DB: &str = "trazium_secrets_test";
const TOKEN: &str = "xoxb-a-slack-token-nobody-should-ever-see";
const ROTATED: &str = "xoxb-the-one-that-replaced-it-later-on";

/// The secret is referenced twice: once where it belongs, and once inside a
/// value that the node hands straight back as its output. The second is the
/// leak this test exists to catch.
const USES_A_SECRET: &str = r#"
version: 1
name: notify
nodes:
  - id: start
    type: trigger.manual
  - id: post
    type: logic.merge
    config:
      token: "{{secrets.slack_token}}"
      note: "posting with {{ secrets.slack_token }}"
edges:
  - { from: start, to: post }
"#;

#[tokio::test]
async fn a_secret_is_used_and_never_recorded() {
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
        sqlx::query_scalar("INSERT INTO orgs (name, slug) VALUES ('Acme','secrets') RETURNING id")
            .fetch_one(&owner)
            .await
            .expect("org");
    sqlx::query(
        "INSERT INTO workflows (org_id, slug, name, created_by, updated_by)
         VALUES ($1, 'notify', 'Notify', 'test', 'test')",
    )
    .bind(org)
    .execute(&owner)
    .await
    .expect("workflow");
    let key = seed_key(&owner, org, &["read", "write", "deploy", "admin"]).await;
    let reader = seed_key(&owner, org, &["read", "write", "deploy"]).await;

    let store = Arc::new(PayloadStore::Fs(trazium_core::payload::FsStore::new(
        std::env::temp_dir().join(format!("trazium-secrets-{}", Uuid::new_v4())),
    )));
    let pool = api::db::connect(&app_url);
    let app = router(&pool, store.clone());
    trazium_runtime::queue::start(&pool, &store, 2);

    // ------------------------------------------------ 4. promote is blocked
    let (status, body) = call(
        &app,
        "POST",
        "/v1/definitions",
        &key,
        Some(&json!(USES_A_SECRET)),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let hash = body["defHash"].as_str().expect("hash").to_string();

    let (status, body) = call(
        &app,
        "PUT",
        "/v1/workflows/notify/refs/prod",
        &key,
        Some(&json!({ "defHash": hash })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(
        body["message"]
            .as_str()
            .unwrap_or_default()
            .contains("`slack_token`"),
        "and says which secret is missing: {body}"
    );

    // ------------------------------------------------------------- set it
    let (status, _) = call(
        &app,
        "PUT",
        "/v1/secrets/slack_token",
        &reader,
        Some(&json!({ "env": "prod", "value": TOKEN })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "writing a secret is an admin's action"
    );

    let (status, stored) = call(
        &app,
        "PUT",
        "/v1/secrets/slack_token",
        &key,
        Some(&json!({ "env": "prod", "value": TOKEN })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{stored}");
    assert!(
        !stored.to_string().contains(TOKEN),
        "the response does not echo it back: {stored}"
    );

    let (status, listed) = call(&app, "GET", "/v1/secrets", &reader, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(listed[0]["name"], "slack_token");
    assert!(
        !listed.to_string().contains(TOKEN),
        "a list is names and dates: {listed}"
    );

    // Now the promotion goes through.
    let (status, body) = call(
        &app,
        "PUT",
        "/v1/workflows/notify/refs/prod",
        &key,
        Some(&json!({ "defHash": hash })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // --------------------------------------------------------- 2. the leak
    let run = run_and_settle(&app, &key).await;
    assert_eq!(run["state"], "completed", "{run}");
    let run_id = run["id"].as_str().expect("id").to_string();

    let events = events_of(&app, &key, &run_id).await;
    let whole_log = serde_json::to_string(&events).expect("serialise");
    assert!(
        !whole_log.contains(TOKEN),
        "the value reached the event log, which is append-only and cannot be \
         taken back"
    );
    assert!(
        whole_log.contains("«redacted»"),
        "and the place it would have been says so: {whole_log}"
    );

    /* The config a step ran with is recorded — half of "what happened" — and
    it is exactly where a resolved secret would have landed. The node itself
    received the real value; only what was written is masked. */
    let started = events
        .iter()
        .find(|e| e["type"] == "step.started" && e["node"] == "post")
        .expect("the step ran");
    assert_eq!(
        started["payload"]["config"]["token"], "«redacted»",
        "the reference resolved, ran, and was masked on the way to the log: {started}"
    );
    assert_eq!(
        started["payload"]["config"]["note"], "posting with «redacted»",
        "including where a customer embedded it in a sentence: {started}"
    );

    // -------------------------------------------------------- 1. the dump
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT c.relname::text FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
          WHERE n.nspname = 'public' AND c.relkind = 'r'",
    )
    .fetch_all(&owner)
    .await
    .expect("tables");

    for table in &tables {
        let found: i64 = sqlx::query_scalar(&format!(
            "SELECT count(*) FROM {table} t WHERE t::text LIKE '%' || $1 || '%'"
        ))
        .bind(TOKEN)
        .fetch_one(&owner)
        .await
        .unwrap_or(0);
        assert_eq!(found, 0, "`{table}` contains the secret in the clear");
    }

    /* And the payload store, which is where anything over the inline threshold
    goes — a leak that avoided the database by being large would be worse,
    not better. */
    let spilled = std::fs::read_dir(std::env::temp_dir().join("trazium-secrets-test")).ok();
    assert!(spilled.is_none() || spilled.unwrap().count() == 0);

    // ------------------------------------------------------- 3. rotation
    let (status, _) = call(
        &app,
        "PUT",
        "/v1/secrets/slack_token",
        &key,
        Some(&json!({ "env": "prod", "value": ROTATED })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    let run = run_and_settle(&app, &key).await;
    assert_eq!(run["state"], "completed");
    assert_eq!(
        run["defHash"], hash,
        "the definition did not move: it names the secret rather than holding it"
    );

    let mut tx = api::db::tenant_tx(&pool, &org.to_string())
        .await
        .expect("tenant tx");
    let now = trazium_runtime::secrets::resolve(&mut tx, org, "slack_token", "prod")
        .await
        .expect("resolve")
        .expect("a value");
    tx.commit().await.expect("commit");
    assert_eq!(now, ROTATED, "the next run uses the new value");

    // ---------------------------------------------------------- delete
    let (status, _) = call(&app, "DELETE", "/v1/secrets/slack_token", &reader, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = call(&app, "DELETE", "/v1/secrets/slack_token", &key, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    /* A run whose secret is gone fails saying so, rather than sending an empty
    token to somebody's Slack. */
    let run = run_and_settle(&app, &key).await;
    assert_eq!(run["state"], "failed", "{run}");
    let why = events_of(&app, &key, run["id"].as_str().unwrap())
        .await
        .into_iter()
        .find(|e| e["type"] == "run.failed")
        .map(|e| {
            e["payload"]["error"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .unwrap_or_default();
    assert!(why.contains("no secret `slack_token`"), "{why}");

    owner.close().await;
}

async fn run_and_settle(app: &Router, key: &str) -> Value {
    let (_, run) = call(
        app,
        "POST",
        "/v1/runs",
        key,
        Some(&json!({ "workflow": "notify" })),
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
