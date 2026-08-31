//! The plan, enforced without cutting anybody off by surprise.
//!
//! Two halves, and the second is the one that could do damage.
//!
//! **The quota** refuses to *start* a run past the month's allowance, warns
//! before it gets there, and never touches a run already going. A limit that
//! stops work in flight is not a limit, it is an outage with a reason.
//!
//! **Retention** deletes whole runs or none. An event carries the hash of the
//! one before it, so removing the first fifty events of a chain leaves the rest
//! unverifiable — `verify` would report a divergence and it would be right.
//! This checks the thing that would be catastrophic to get wrong: after a
//! sweep, everything still present still verifies.

use std::sync::Arc;

use api::auth::{AppState, RateLimiter, mint};
use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode},
};
use chrono::{Duration, Utc};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use trazium_core::payload::PayloadStore;
use uuid::Uuid;

const TEST_DB: &str = "trazium_quota_test";

const WORKFLOW: &str = r#"
version: 1
name: metered
nodes:
  - id: inbound
    type: trigger.manual
  - id: done
    type: logic.merge
edges:
  - { from: inbound, to: done }
"#;

#[tokio::test]
async fn a_plan_is_enforced_at_the_door_and_never_mid_run() {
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
        sqlx::query_scalar("INSERT INTO orgs (name, slug) VALUES ('Acme','quota') RETURNING id")
            .fetch_one(&db)
            .await
            .expect("org");
    sqlx::query(
        "INSERT INTO workflows (org_id, slug, name, created_by, updated_by)
         VALUES ($1, 'metered', 'Metered', 'test', 'test')",
    )
    .bind(org)
    .execute(&db)
    .await
    .expect("workflow");

    /* A small plan, so the boundary is reachable in a test. Three runs a
    month is not a product; it is the same arithmetic as ten thousand. */
    sqlx::query(
        "INSERT INTO tenant_limits (org_id, runs_per_month, retention_days, concurrency)
         VALUES ($1, 3, 90, 5)
         ON CONFLICT (org_id) DO UPDATE SET runs_per_month = 3, retention_days = 90",
    )
    .bind(org)
    .execute(&db)
    .await
    .expect("limits");

    let key = seed_key(&db, org, &["read", "write", "deploy"]).await;
    let store = Arc::new(PayloadStore::Fs(trazium_core::payload::FsStore::new(
        std::env::temp_dir().join(format!("trazium-quota-{}", Uuid::new_v4())),
    )));
    let pool = api::db::connect(&app_url);
    let app = router(&pool, store.clone());
    trazium_runtime::queue::start(&pool, &store, 2);

    deploy(&app, &key, "metered", WORKFLOW).await;

    // ------------------------------------------------- 1. up to the allowance
    let mut started = Vec::new();
    for n in 1..=3 {
        let (status, run) = call(
            &app,
            "POST",
            "/v1/runs",
            &key,
            Some(&json!({ "workflow": "metered", "input": {} })),
        )
        .await;
        assert_eq!(status, StatusCode::ACCEPTED, "run {n} of 3: {run}");
        started.push(run["id"].as_str().expect("id").to_string());
    }

    // ------------------------------------------------- 2. and then refused
    let (status, refused) = call(
        &app,
        "POST",
        "/v1/runs",
        &key,
        Some(&json!({ "workflow": "metered", "input": {} })),
    )
    .await;
    assert_eq!(status, StatusCode::PAYMENT_REQUIRED, "{refused}");
    assert_eq!(refused["code"], "quota_exceeded");

    let said = refused["message"].as_str().unwrap_or_default();
    for fact in ["3 runs", "allows 3", "resets on"] {
        assert!(
            said.contains(fact),
            "a refusal has to say how far over, out of what, and until when — \
             `{fact}` is missing from: {said}"
        );
    }
    assert!(
        said.contains("already going are unaffected"),
        "the first thing somebody needs to know is whether production just \
         stopped: {said}"
    );

    // --------------------------- 3. the runs that started are untouched by it
    for id in &started {
        let settled = settle(&app, &key, id).await;
        assert_eq!(
            settled["state"], "completed",
            "a run that started finishes, whatever the plan says afterwards: {settled}"
        );
    }

    // ------------------------------------- 4. and it was warned before refused
    let control = api::refs::control_run(org).to_string();
    let (_, events) = call(
        &app,
        "GET",
        &format!("/v1/runs/{control}/events?limit=500"),
        &key,
        None,
    )
    .await;
    let warnings: Vec<&Value> = events["events"]
        .as_array()
        .expect("a chain")
        .iter()
        .filter(|e| e["type"] == "quota.warned")
        .collect();

    assert!(
        !warnings.is_empty(),
        "nobody should learn their limit from a refusal: {events}"
    );
    let last = warnings.last().expect("a warning");
    assert_eq!(last["payload"]["allowed"], 3);
    assert!(last["payload"]["threshold"].as_i64().unwrap_or(0) >= 80);

    /* Once per threshold, however many runs cross it. A warning that arrives
    on every run past 80% is a warning somebody filters. */
    let at_95 = warnings
        .iter()
        .filter(|e| e["payload"]["threshold"] == 95)
        .count();
    assert!(at_95 <= 1, "the 95% warning went out {at_95} times");

    // ------------------------------------------------- 5. and usage says so
    let (status, usage) = call(&app, "GET", "/v1/usage?range=30d", &key, None).await;
    assert_eq!(status, StatusCode::OK, "{usage}");
    assert_eq!(usage["plan"]["runsUsed"], 3);
    assert_eq!(usage["plan"]["runsAllowed"], 3);
    assert_eq!(usage["plan"]["retentionDays"], 90);
    assert!(usage["plan"]["resetsAt"].is_string());
    assert!(
        usage["plan"]["oldestRun"].is_string(),
        "a retention promise means little without the history actually held"
    );

    db.close().await;
}

#[tokio::test]
async fn retention_takes_whole_runs_and_what_remains_still_verifies() {
    let Ok(admin_url) = std::env::var("TEST_DATABASE_URL") else {
        return;
    };
    const RETAIN_DB: &str = "trazium_retention_test";

    let (authority, _) = admin_url.rsplit_once('/').expect("url with a database");
    let host = authority
        .rsplit_once('@')
        .map(|(_, h)| h)
        .unwrap_or_else(|| authority.trim_start_matches("postgres://"));
    let owner_url = format!("{authority}/{RETAIN_DB}");
    let app_url = format!("postgres://trazium_app:trazium_app@{host}/{RETAIN_DB}");

    let admin = PgPool::connect(&admin_url).await.expect("connect admin");
    sqlx::query(&format!("DROP DATABASE IF EXISTS {RETAIN_DB} WITH (FORCE)"))
        .execute(&admin)
        .await
        .expect("drop");
    sqlx::query(&format!("CREATE DATABASE {RETAIN_DB}"))
        .execute(&admin)
        .await
        .expect("create");
    admin.close().await;
    api::db::migrate(&owner_url).await.expect("migrations");

    let db = PgPool::connect(&owner_url).await.expect("connect owner");
    let org: Uuid =
        sqlx::query_scalar("INSERT INTO orgs (name, slug) VALUES ('Acme','retain') RETURNING id")
            .fetch_one(&db)
            .await
            .expect("org");
    sqlx::query(
        "INSERT INTO workflows (org_id, slug, name, created_by, updated_by)
         VALUES ($1, 'metered', 'Metered', 'test', 'test')",
    )
    .bind(org)
    .execute(&db)
    .await
    .expect("workflow");
    /* One day, which is the DoD's own window. */
    sqlx::query(
        "INSERT INTO tenant_limits (org_id, retention_days) VALUES ($1, 1)
         ON CONFLICT (org_id) DO UPDATE SET retention_days = 1",
    )
    .bind(org)
    .execute(&db)
    .await
    .expect("limits");

    let key = seed_key(&db, org, &["read", "write", "deploy"]).await;
    let store = Arc::new(PayloadStore::Fs(trazium_core::payload::FsStore::new(
        std::env::temp_dir().join(format!("trazium-retain-{}", Uuid::new_v4())),
    )));
    let pool = api::db::connect(&app_url);
    let app = router(&pool, store.clone());
    trazium_runtime::queue::start(&pool, &store, 2);

    deploy(&app, &key, "metered", WORKFLOW).await;

    // Three runs today, and each backdated afterwards to a different age.
    let mut runs = Vec::new();
    for _ in 0..3 {
        let (_, run) = call(
            &app,
            "POST",
            "/v1/runs",
            &key,
            Some(&json!({ "workflow": "metered", "input": {} })),
        )
        .await;
        let id = run["id"].as_str().expect("id").to_string();
        settle(&app, &key, &id).await;
        runs.push(id);
    }

    let old: Uuid = runs[0].parse().expect("uuid");
    let older: Uuid = runs[1].parse().expect("uuid");
    let recent: Uuid = runs[2].parse().expect("uuid");

    for (id, age) in [(old, 3), (older, 10)] {
        sqlx::query("UPDATE runs SET started_at = $2 WHERE id = $1")
            .bind(id)
            .bind(Utc::now() - Duration::days(age))
            .execute(&db)
            .await
            .expect("backdate");
    }

    /* A fourth that is old but has not finished. Age is not a reason to take
    a run somebody is still waiting on — a three-day approval is work, not
    expired evidence. */
    let waiting: Uuid = sqlx::query_scalar(
        "INSERT INTO runs (org_id, workflow_slug, env_slug, def_hash, state, trigger, started_at)
         SELECT $1, 'metered', 'prod', def_hash, 'waiting_approval', 'manual', $2
           FROM runs WHERE id = $3
         RETURNING id",
    )
    .bind(org)
    .bind(Utc::now() - Duration::days(30))
    .bind(recent)
    .fetch_one(&db)
    .await
    .expect("a parked run");

    // --------------------------------------------------------- the sweep
    let swept = trazium_runtime::retention::sweep(&pool, &store)
        .await
        .expect("sweep");
    assert_eq!(swept.runs, 2, "the two past the window, and only those");
    assert!(swept.events > 0);

    // ------------------------------------------- 1. what went, went whole
    for gone in [old, older] {
        let events: i64 = sqlx::query_scalar("SELECT count(*) FROM events WHERE run_id = $1")
            .bind(gone)
            .fetch_one(&db)
            .await
            .expect("count");
        assert_eq!(events, 0, "{gone} left events behind without its run");

        let heads: i64 = sqlx::query_scalar("SELECT count(*) FROM chain_heads WHERE run_id = $1")
            .bind(gone)
            .fetch_one(&db)
            .await
            .expect("count");
        assert_eq!(
            heads, 0,
            "a chain head without its events is a run that looks verifiable \
             and is not"
        );
    }

    // ------------------------------------------ 2. what stayed, stayed whole
    for kept in [recent, waiting] {
        let present: i64 = sqlx::query_scalar("SELECT count(*) FROM runs WHERE id = $1")
            .bind(kept)
            .fetch_one(&db)
            .await
            .expect("count");
        assert_eq!(present, 1, "{kept} was taken and should not have been");
    }

    /* The one that matters: the surviving run still verifies. A retention
    policy that leaves a chain unverifiable has manufactured a divergence, and
    a customer cannot tell that apart from tampering. */
    let (status, report) = call(
        &app,
        "POST",
        &format!("/v1/runs/{recent}/verify"),
        &key,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{report}");
    assert_eq!(
        report["exitCode"], 0,
        "what survives a sweep still adds up: {report}"
    );

    // -------------------------------------- 3. and the gap has an explanation
    let control = api::refs::control_run(org).to_string();
    let (_, events) = call(
        &app,
        "GET",
        &format!("/v1/runs/{control}/events?limit=500"),
        &key,
        None,
    )
    .await;
    let applied = events["events"]
        .as_array()
        .expect("a chain")
        .iter()
        .find(|e| e["type"] == "retention.applied")
        .expect("the deletion is recorded where the history is");
    assert_eq!(applied["payload"]["runs"], 2);
    assert_eq!(applied["payload"]["retention_days"], 1);

    // A second sweep finds nothing, and says nothing.
    let again = trazium_runtime::retention::sweep(&pool, &store)
        .await
        .expect("sweep");
    assert_eq!(again.runs, 0, "a sweep with nothing to do is quiet");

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
