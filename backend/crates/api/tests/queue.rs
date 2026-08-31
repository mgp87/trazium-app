//! What the queue promises: a tenant gets the slots it pays for, no more, and
//! nobody else's.
//!
//!   1. a limit of three and ten runs never puts four of that tenant in flight,
//!      and all ten finish;
//!   2. two tenants do not take each other's slots — a customer at its limit
//!      cannot stall another customer's queue;
//!   3. a claim held by a worker that never came back is released, and the run
//!      is picked up rather than lost;
//!   4. the counter a person reads is the number the limiter enforces.
//!
//! Concurrency is observed rather than inferred: a sampler watches the same
//! function the limiter uses while the runs drain, and the assertion is on the
//! highest number it ever saw.

use std::sync::{
    Arc,
    atomic::{AtomicI64, Ordering},
};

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

const TEST_DB: &str = "trazium_queue_test";
const LIMIT: i32 = 3;
const RUNS: usize = 10;

/// Long enough that runs overlap and a limit means something, short enough that
/// the test is not a coffee break.
const SLOW: &str = r#"
version: 1
name: slow
nodes:
  - id: start
    type: trigger.manual
  - id: a
    type: logic.merge
  - id: b
    type: logic.merge
  - id: c
    type: logic.merge
edges:
  - { from: start, to: a }
  - { from: a, to: b }
  - { from: b, to: c }
"#;

#[tokio::test]
async fn a_tenant_gets_its_slots_and_nobody_elses() {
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

    let owner = PgPool::connect(&owner_url).await.expect("connect owner");
    let busy = seed_org(&owner, "Busy", "queue-busy", LIMIT).await;
    let quiet = seed_org(&owner, "Quiet", "queue-quiet", LIMIT).await;
    let busy_key = seed_key(&owner, busy, &["read", "write", "deploy"]).await;
    let quiet_key = seed_key(&owner, quiet, &["read", "write", "deploy"]).await;

    let store = Arc::new(PayloadStore::Fs(trazium_core::payload::FsStore::new(
        std::env::temp_dir().join(format!("trazium-queue-{}", Uuid::new_v4())),
    )));
    let pool = api::db::connect(&app_url);
    let app = router(&pool, store.clone());

    for key in [&busy_key, &quiet_key] {
        let (status, body) = call(&app, "POST", "/v1/definitions", key, Some(SLOW)).await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        let hash = body["defHash"].as_str().expect("hash").to_string();
        let (status, _) = call(
            &app,
            "PUT",
            "/v1/workflows/slow/refs/prod",
            key,
            Some(&json!({ "defHash": hash }).to_string()),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
    }

    /* Watch what the limiter sees while the queue drains. More workers than
    the limit on purpose: if the limit lived in the number of workers rather
    than in the claim, this is where it would show. */
    let highest = Arc::new(AtomicI64::new(0));
    let watching = {
        let pool = pool.clone();
        let highest = highest.clone();
        tokio::spawn(async move {
            for _ in 0..600 {
                if let Ok((running, _, _)) = trazium_runtime::queue::slots(&pool, busy).await {
                    highest.fetch_max(running, Ordering::Relaxed);
                }
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
        })
    };

    trazium_runtime::queue::start(&pool, &store, 8);

    for _ in 0..RUNS {
        let (status, body) = call(
            &app,
            "POST",
            "/v1/runs",
            &busy_key,
            Some(&json!({ "workflow": "slow" }).to_string()),
        )
        .await;
        assert_eq!(status, StatusCode::ACCEPTED, "{body}");
        assert_eq!(
            body["state"], "pending",
            "a run waits its turn rather than claiming to be running: {body}"
        );
    }

    // The other tenant, queued behind nothing of its own.
    let (_, quiet_run) = call(
        &app,
        "POST",
        "/v1/runs",
        &quiet_key,
        Some(&json!({ "workflow": "slow" }).to_string()),
    )
    .await;

    // ------------------------------------------------------- 2. no starving
    /* The quiet tenant's single run finishes while the busy one still has a
    backlog. If a busy customer could stall the queue, this is the assertion
    that fails. */
    let quiet_id = quiet_run["id"].as_str().expect("id");
    let finished = settle(&app, &quiet_key, quiet_id).await;
    assert_eq!(
        finished["state"], "completed",
        "a quiet tenant is not made to wait behind a busy one: {finished}"
    );

    // ------------------------------------------------------ 1. all ten, capped
    for _ in 0..600 {
        let (_, body) = call(&app, "GET", "/v1/runs?limit=50", &busy_key, None).await;
        let states: Vec<&str> = body
            .as_array()
            .expect("runs")
            .iter()
            .filter_map(|r| r["state"].as_str())
            .collect();
        if states.len() == RUNS && states.iter().all(|s| *s == "completed") {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }

    let (_, body) = call(&app, "GET", "/v1/runs?limit=50", &busy_key, None).await;
    let completed = body
        .as_array()
        .expect("runs")
        .iter()
        .filter(|r| r["state"] == "completed")
        .count();
    assert_eq!(completed, RUNS, "every queued run finished: {body}");

    watching.await.ok();
    let peak = highest.load(Ordering::Relaxed);
    assert!(
        peak > 0,
        "the sampler never saw a run in flight, so it proved nothing"
    );
    assert!(
        peak <= LIMIT as i64,
        "the tenant's limit is {LIMIT} and {peak} were in flight at once"
    );

    // ------------------------------------------------ 4. the counter is honest
    let (status, slots) = call(&app, "GET", "/v1/usage/slots", &busy_key, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(slots["concurrency"], LIMIT);
    assert_eq!(slots["running"], 0, "nothing is in flight now: {slots}");
    assert_eq!(slots["queued"], 0);

    // --------------------------------------------- 3. a claim nobody will finish
    let orphan: Uuid = sqlx::query_scalar(
        "INSERT INTO runs (org_id, workflow_slug, env_slug, def_hash, state, trigger)
         SELECT $1, 'slow', 'prod', def_hash, 'pending', 'manual'
           FROM definitions WHERE org_id = $1 LIMIT 1
         RETURNING id",
    )
    .bind(busy)
    .fetch_one(&owner)
    .await
    .expect("run");
    sqlx::query(
        "INSERT INTO run_queue (org_id, run_id, claimed_by, claimed_at)
         VALUES ($1, $2, 'a worker that died', now() - interval '1 hour')",
    )
    .bind(busy)
    .bind(orphan)
    .execute(&owner)
    .await
    .expect("stale claim");

    let released =
        trazium_runtime::queue::release_stale(&pool, std::time::Duration::from_secs(300))
            .await
            .expect("reaper");
    assert_eq!(
        released, 1,
        "the claim of a worker that never came back is freed"
    );

    let recovered = settle(&app, &busy_key, &orphan.to_string()).await;
    assert!(
        matches!(recovered["state"].as_str(), Some("completed")),
        "and the run is picked up rather than lost: {recovered}"
    );

    owner.close().await;
}

async fn settle(app: &Router, key: &str, id: &str) -> Value {
    for _ in 0..600 {
        let (_, body) = call(app, "GET", &format!("/v1/runs/{id}"), key, None).await;
        if matches!(
            body["state"].as_str(),
            Some("completed" | "failed" | "cancelled")
        ) {
            return body;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    panic!("run {id} never finished");
}

async fn seed_org(owner: &PgPool, name: &str, slug: &str, concurrency: i32) -> Uuid {
    let id: Uuid = sqlx::query_scalar("INSERT INTO orgs (name, slug) VALUES ($1, $2) RETURNING id")
        .bind(name)
        .bind(slug)
        .fetch_one(owner)
        .await
        .expect("org");
    sqlx::query("INSERT INTO tenant_limits (org_id, concurrency) VALUES ($1, $2)")
        .bind(id)
        .bind(concurrency)
        .execute(owner)
        .await
        .expect("limits");
    sqlx::query(
        "INSERT INTO workflows (org_id, slug, name, created_by, updated_by)
         VALUES ($1, 'slow', 'Slow', 'test', 'test')",
    )
    .bind(id)
    .execute(owner)
    .await
    .expect("workflow");
    id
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
    body: Option<&str>,
) -> (StatusCode, Value) {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", format!("Bearer {token}"));
    let req = match body {
        Some(b) => req
            .header(
                "content-type",
                if b.trim_start().starts_with('{') {
                    "application/json"
                } else {
                    "application/yaml"
                },
            )
            .body(Body::from(b.to_string())),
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
