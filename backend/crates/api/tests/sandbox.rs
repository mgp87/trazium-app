//! A script cannot take the system with it.
//!
//! F-023's definition of done, and the reason this file exists rather than the
//! unit tests being enough: `while(true){}` failing cleanly in isolation proves
//! the sandbox stops. It does not prove that the *run* fails cleanly, that the
//! worker survives, that the queue keeps moving, or that another tenant's work
//! is untouched — and those are the properties that matter when the script
//! belongs to a customer.
//!
//! So this starts two runs at once: one that spins forever, one that does
//! ordinary work. The second must finish, and it must finish while the first is
//! still burning.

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

const TEST_DB: &str = "trazium_sandbox_test";

/// A workflow whose middle step is whatever script it is handed.
fn workflow(name: &str, code: &str) -> String {
    format!(
        r#"
version: 1
name: {name}
nodes:
  - id: inbound
    type: trigger.manual
  - id: shape
    type: code.custom
    config:
      code: |
        {code}
  - id: done
    type: logic.merge
edges:
  - {{ from: inbound, to: shape }}
  - {{ from: shape, to: done }}
"#
    )
}

#[tokio::test]
async fn a_script_that_spins_takes_only_its_own_run_with_it() {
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
        sqlx::query_scalar("INSERT INTO orgs (name, slug) VALUES ('Acme','sandbox') RETURNING id")
            .fetch_one(&db)
            .await
            .expect("org");
    for slug in ["spinner", "worker"] {
        sqlx::query(
            "INSERT INTO workflows (org_id, slug, name, created_by, updated_by)
             VALUES ($1, $2, $2, 'test', 'test')",
        )
        .bind(org)
        .bind(slug)
        .execute(&db)
        .await
        .expect("workflow");
    }
    let key = seed_key(&db, org, &["read", "write", "deploy"]).await;

    let store = Arc::new(PayloadStore::Fs(trazium_core::payload::FsStore::new(
        std::env::temp_dir().join(format!("trazium-sandbox-{}", Uuid::new_v4())),
    )));
    let pool = api::db::connect(&app_url);
    let app = router(&pool, store.clone());

    /* Two workers, as `main` starts them. One will be occupied by the spinner
    for its two seconds; the other must carry on. */
    trazium_runtime::queue::start(&pool, &store, 2);

    deploy(
        &app,
        &key,
        "spinner",
        &workflow("spinner", "while (true) {}"),
    )
    .await;
    deploy(
        &app,
        &key,
        "worker",
        &workflow(
            "worker",
            "return { total: input.items.reduce((s, i) => s + i, 0) };",
        ),
    )
    .await;

    // ------------------------------------------ 1. both start, both settle
    let started = std::time::Instant::now();
    let spinner = start(&app, &key, "spinner", json!({})).await;
    let worker = start(
        &app,
        &key,
        "worker",
        json!({ "items": (1..=1000).collect::<Vec<i64>>() }),
    )
    .await;

    let good = settle(&app, &key, &worker).await;
    assert_eq!(
        good["state"], "completed",
        "ordinary work finished while a script was spinning beside it: {good}"
    );
    assert!(
        started.elapsed() < std::time::Duration::from_secs(20),
        "and it did not wait for the spinner to give up"
    );

    let bad = settle(&app, &key, &spinner).await;
    assert_eq!(bad["state"], "failed", "{bad}");

    // ------------------------------ 2. the failure says what happened, once
    let events = events_of(&app, &key, &spinner).await;
    let failed = events
        .iter()
        .find(|e| e["type"] == "step.failed")
        .expect("the step said so itself");
    assert_eq!(failed["node"], "shape");
    let why = failed["payload"]["error"].as_str().unwrap_or_default();
    assert!(
        why.contains("did not finish"),
        "a script that never stopped is not the same sentence as one with a \
         bug in it: {why}"
    );

    /* And it stopped rather than being killed: the run has a proper ending,
    which is what makes it verifiable rather than merely over. */
    let (status, report) = call(
        &app,
        "POST",
        &format!("/v1/runs/{spinner}/verify"),
        &key,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{report}");
    assert_eq!(
        report["exitCode"], 0,
        "the chain of a run that was stopped still adds up: {report}"
    );

    // ------------------------------------- 3. the work itself was done right
    let done = events_of(&app, &key, &worker)
        .await
        .into_iter()
        .find(|e| e["type"] == "step.completed" && e["node"] == "shape")
        .expect("the script's step");
    assert_eq!(
        done["payload"]["output"]["total"], 500_500,
        "a thousand items is ordinary work, not a budget to fight: {done}"
    );

    // --------------------------------- 4. and the queue is still moving after
    deploy(
        &app,
        &key,
        "worker",
        &workflow("worker", "return { after: input.value * 2 };"),
    )
    .await;
    let later = start(&app, &key, "worker", json!({ "value": 21 })).await;
    let after = settle(&app, &key, &later).await;
    assert_eq!(
        after["state"], "completed",
        "a worker that carried a spinning script is a worker still working: {after}"
    );

    db.close().await;
}

/// A script that reaches for something is a script that finds nothing.
#[tokio::test]
async fn a_script_has_nothing_to_reach_for() {
    let Ok(admin_url) = std::env::var("TEST_DATABASE_URL") else {
        return;
    };
    const REACH_DB: &str = "trazium_sandbox_reach_test";

    let (authority, _) = admin_url.rsplit_once('/').expect("url with a database");
    let host = authority
        .rsplit_once('@')
        .map(|(_, h)| h)
        .unwrap_or_else(|| authority.trim_start_matches("postgres://"));

    let admin = PgPool::connect(&admin_url).await.expect("connect admin");
    sqlx::query(&format!("DROP DATABASE IF EXISTS {REACH_DB} WITH (FORCE)"))
        .execute(&admin)
        .await
        .expect("drop");
    sqlx::query(&format!("CREATE DATABASE {REACH_DB}"))
        .execute(&admin)
        .await
        .expect("create");
    admin.close().await;
    api::db::migrate(&format!("{authority}/{REACH_DB}"))
        .await
        .expect("migrations");

    let db = PgPool::connect(&format!("{authority}/{REACH_DB}"))
        .await
        .expect("connect owner");
    let org: Uuid =
        sqlx::query_scalar("INSERT INTO orgs (name, slug) VALUES ('Acme','reach') RETURNING id")
            .fetch_one(&db)
            .await
            .expect("org");
    sqlx::query(
        "INSERT INTO workflows (org_id, slug, name, created_by, updated_by)
         VALUES ($1, 'probe', 'Probe', 'test', 'test')",
    )
    .bind(org)
    .execute(&db)
    .await
    .expect("workflow");
    let key = seed_key(&db, org, &["read", "write", "deploy"]).await;

    let store = Arc::new(PayloadStore::Fs(trazium_core::payload::FsStore::new(
        std::env::temp_dir().join(format!("trazium-reach-{}", Uuid::new_v4())),
    )));
    let pool = api::db::connect(&format!(
        "postgres://trazium_app:trazium_app@{host}/{REACH_DB}"
    ));
    let app = router(&pool, store.clone());
    trazium_runtime::queue::start(&pool, &store, 1);

    /* What a script can see of the world it runs in. Each of these is
    `undefined` because it does not exist — not because something refused it,
    which is the difference between a sandbox and a deny-list. */
    deploy(
        &app,
        &key,
        "probe",
        &workflow(
            "probe",
            "return { fetch: typeof fetch, require: typeof require, \
             process: typeof process, std: typeof globalThis.std };",
        ),
    )
    .await;

    let run = start(&app, &key, "probe", json!({})).await;
    let settled = settle(&app, &key, &run).await;
    assert_eq!(settled["state"], "completed", "{settled}");

    let out = events_of(&app, &key, &run)
        .await
        .into_iter()
        .find(|e| e["type"] == "step.completed" && e["node"] == "shape")
        .expect("the probe's step");

    for absent in ["fetch", "require", "process", "std"] {
        assert_eq!(
            out["payload"]["output"][absent], "undefined",
            "`{absent}` exists inside the sandbox: {out}"
        );
    }

    db.close().await;
}

/* ------------------------------------------------------------- plumbing */

async fn deploy(app: &Router, key: &str, slug: &str, definition: &str) {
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
        &format!("/v1/workflows/{slug}/refs/prod"),
        key,
        Some(&json!({ "defHash": hash })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

async fn start(app: &Router, key: &str, slug: &str, input: Value) -> String {
    let (status, run) = call(
        app,
        "POST",
        "/v1/runs",
        key,
        Some(&json!({ "workflow": slug, "input": input })),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{run}");
    run["id"].as_str().expect("id").to_string()
}

async fn settle(app: &Router, key: &str, id: &str) -> Value {
    for _ in 0..800 {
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
