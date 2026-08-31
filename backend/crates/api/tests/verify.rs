//! Verification against a real Postgres and a real payload store.
//!
//! The tampering is done the way it would really have to be done: as the
//! database owner, because the app role holds no UPDATE on `events` (0007), and
//! by rewriting the stored object directly, because nothing in the api can
//! rewrite a payload either. Both are the threat this feature exists for —
//! someone with access below the application — and both must come back with a
//! seq, not a shrug.

use std::sync::Arc;

use api::{
    auth::{AppState, RateLimiter, mint},
    verify::verify,
};
use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode},
};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use trazium_core::payload::{FsStore, PayloadStore};
use trazium_runtime::events::{NewEvent, append};
use uuid::Uuid;

const TEST_DB: &str = "trazium_verify_test";
/// Enough events that a named seq is a real answer and not a coin toss.
const EVENTS: i64 = 25;
/// Over the 32 KiB inline threshold, so this one lands in the payload store.
const BIG_AT: i64 = 7;

#[tokio::test]
async fn a_run_verifies_until_something_changes() {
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
    let org: Uuid =
        sqlx::query_scalar("INSERT INTO orgs (name, slug) VALUES ('A','verify-a') RETURNING id")
            .fetch_one(&owner)
            .await
            .expect("org");
    let reader = seed_token(&owner, org, &["read"]).await;

    let pool = api::db::connect(&app_url);
    let root = std::env::temp_dir().join(format!("trazium-verify-{}", Uuid::new_v4()));
    let store = Arc::new(PayloadStore::Fs(FsStore::new(&root)));

    /* A run row, with the workflow and definition it FKs onto. The projection
    is not optional here: `verifications.run_id` references it, because a
    verification is always of something that ran. F-020 will create these
    rows for real; this is that shape, seeded. */
    let run = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO workflows (org_id, slug, name, created_by, updated_by)
         VALUES ($1, 'demo', 'Demo', 'test', 'test')",
    )
    .bind(org)
    .execute(&owner)
    .await
    .expect("workflow");
    sqlx::query(
        "INSERT INTO definitions (org_id, def_hash, content, created_by)
         VALUES ($1, $2, '{}'::jsonb, 'test')",
    )
    .bind(org)
    .bind("d".repeat(64))
    .execute(&owner)
    .await
    .expect("definition");
    sqlx::query(
        "INSERT INTO runs (id, org_id, workflow_slug, env_slug, def_hash, trigger)
         VALUES ($1, $2, 'demo', 'prod', $3, 'manual')",
    )
    .bind(run)
    .bind(org)
    .bind("d".repeat(64))
    .execute(&owner)
    .await
    .expect("run");
    let mut spilled_hash = String::new();
    for i in 1..=EVENTS {
        let payload = if i == BIG_AT {
            json!({ "transcript": "x".repeat(64 * 1024) })
        } else {
            json!({ "i": i })
        };
        let mut tx = api::db::tenant_tx(&pool, &org.to_string())
            .await
            .expect("tenant tx");
        let stored = append(
            &mut tx,
            &store,
            org,
            NewEvent {
                run_id: run,
                event_type: "step.completed".into(),
                actor: "test".into(),
                node: Some(format!("node-{i}")),
                payload,
            },
        )
        .await
        .expect("append");
        tx.commit().await.expect("commit");
        if i == BIG_AT {
            spilled_hash = stored.payload_hash;
        }
    }

    // -------------------------------------------------------- 1. intact
    let report = run_verify(&pool, &store, org, run).await;
    assert_eq!(report.exit_code, 0, "an untouched run verifies: {report:?}");
    assert!(report.diverges_at.is_none());
    assert!(
        report.checks.iter().all(|c| c.verdict == "pass"),
        "{:?}",
        report.checks
    );

    // The projection follows the record.
    let projected: (Option<bool>, Option<i64>) =
        sqlx::query_as("SELECT chain_ok, diverges_at FROM runs WHERE id = $1")
            .bind(run)
            .fetch_one(&owner)
            .await
            .expect("the run row");
    assert_eq!(projected, (Some(true), None));

    // The report is part of the record.
    let recorded: (i32, String) = sqlx::query_as(
        "SELECT exit_code, chain_head FROM verifications WHERE run_id = $1 ORDER BY ran_at DESC",
    )
    .bind(run)
    .fetch_one(&owner)
    .await
    .expect("a verification row");
    assert_eq!(recorded.0, 0);
    assert_eq!(recorded.1, report.chain_head);

    // Through the API, with the shape the app's seam expects.
    let app = router(&app_url, store.clone());
    let (status, body) = call(&app, &format!("/v1/runs/{run}/verify"), Some(&reader)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["exitCode"], 0);
    assert_eq!(body["chainHead"], report.chain_head);
    assert_eq!(body["checks"][0]["name"], "chain.walk");
    assert_eq!(body["checks"][0]["verdict"], "pass");

    let (status, _) = call(&app, &format!("/v1/runs/{run}/verify"), None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = call(
        &app,
        &format!("/v1/runs/{}/verify", Uuid::new_v4()),
        Some(&reader),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "a run with no log at all");

    // ------------------------------------------- 2. a field edited in the DB
    /* As the owner: the app role cannot do this, which is the point. An actor
    with direct database access is exactly who the chain is evidence
    against. */
    sqlx::query("UPDATE events SET actor = 'not-who-did-it' WHERE run_id = $1 AND seq = 12")
        .bind(run)
        .execute(&owner)
        .await
        .expect("tamper with a row");

    let report = run_verify(&pool, &store, org, run).await;
    assert_eq!(report.exit_code, 1);
    assert_eq!(report.diverges_at, Some(12), "the exact seq, not a range");
    let projected: (Option<bool>, Option<i64>) =
        sqlx::query_as("SELECT chain_ok, diverges_at FROM runs WHERE id = $1")
            .bind(run)
            .fetch_one(&owner)
            .await
            .expect("the run row");
    assert_eq!(projected, (Some(false), Some(12)), "the run says so too");
    let walk = report
        .checks
        .iter()
        .find(|c| c.name == "chain.walk")
        .expect("the walk check");
    assert_eq!(walk.verdict, "fail");
    assert!(
        walk.detail.contains("seq 12") && walk.detail.contains("recomputed"),
        "the detail says what was expected and what was found: {}",
        walk.detail
    );
    assert!(
        report
            .checks
            .iter()
            .any(|c| c.name == "payload.rehash" && c.verdict == "pass"),
        "an edited field is not a payload problem — the checks stay independent"
    );

    // Put it back; the run must verify again, so the failure was the edit and
    // not something the first verify did.
    sqlx::query("UPDATE events SET actor = 'test' WHERE run_id = $1 AND seq = 12")
        .bind(run)
        .execute(&owner)
        .await
        .expect("undo");
    assert_eq!(run_verify(&pool, &store, org, run).await.exit_code, 0);

    // ------------------------------------ 3. a payload rewritten in storage
    /* The event still hashes correctly — nothing in the row changed. Only the
    bytes it names are different, which the walk alone cannot see. */
    let object = root.join(format!(
        "{}/{}/{}",
        &spilled_hash[0..2],
        &spilled_hash[2..4],
        spilled_hash
    ));
    tokio::fs::write(&object, b"a different transcript entirely")
        .await
        .expect("tamper with the blob");

    let report = run_verify(&pool, &store, org, run).await;
    assert_eq!(report.exit_code, 1);
    assert_eq!(report.diverges_at, Some(BIG_AT));
    assert!(
        report
            .checks
            .iter()
            .any(|c| c.name == "chain.walk" && c.verdict == "pass"),
        "the chain is intact — it is the storage that lied"
    );
    let rehash = report
        .checks
        .iter()
        .find(|c| c.name == "payload.rehash")
        .expect("the payload check");
    assert_eq!(rehash.verdict, "fail");
    assert!(
        rehash.detail.contains(&format!("seq {BIG_AT}")),
        "named by seq: {}",
        rehash.detail
    );

    // ---------------------------------------- 4. an event removed entirely
    tokio::fs::remove_file(&object).await.ok();
    sqlx::query("DELETE FROM events WHERE run_id = $1 AND seq = 20")
        .bind(run)
        .execute(&owner)
        .await
        .expect("delete an event");

    let report = run_verify(&pool, &store, org, run).await;
    assert_eq!(report.exit_code, 1);
    assert_eq!(
        report.diverges_at,
        Some(BIG_AT),
        "the earliest divergence wins — the payload is still wrong at 7"
    );
    let walk = report
        .checks
        .iter()
        .find(|c| c.name == "chain.walk")
        .expect("the walk check");
    assert_eq!(
        walk.verdict, "fail",
        "a hole in the sequence is a divergence"
    );
    assert!(
        walk.detail.contains("seq 21"),
        "the gap is named where it is noticed: {}",
        walk.detail
    );

    owner.close().await;
    tokio::fs::remove_dir_all(&root).await.ok();
}

async fn run_verify(
    pool: &PgPool,
    store: &PayloadStore,
    org: Uuid,
    run: Uuid,
) -> api::verify::VerifyReport {
    let mut tx = api::db::tenant_tx(pool, &org.to_string())
        .await
        .expect("tenant tx");
    let report = verify(&mut tx, store, org, run).await.expect("verify");
    tx.commit().await.expect("commit");
    report
}

fn router(app_url: &str, payloads: Arc<PayloadStore>) -> Router {
    api::router(AppState {
        metrics: Arc::new(api::observe::Metrics::default()),
        pool: api::db::connect(app_url),
        limits: Arc::new(RateLimiter::per_minute(10_000)),
        // No throttle in tests: they are one caller by definition.
        sources: Arc::new(RateLimiter::per_minute(1_000_000)),
        payloads,
        workos: api::workos::Workos::from_env(),
    })
}

async fn call(app: &Router, uri: &str, token: Option<&str>) -> (StatusCode, Value) {
    let mut req = Request::builder().method("POST").uri(uri);
    if let Some(token) = token {
        req = req.header("authorization", format!("Bearer {token}"));
    }
    let res = app
        .clone()
        .oneshot(req.body(Body::empty()).expect("request"))
        .await
        .expect("response");
    let status = res.status();
    let bytes = axum::body::to_bytes(res.into_body(), 1 << 22)
        .await
        .expect("body");
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn seed_token(owner: &PgPool, org: Uuid, scopes: &[&str]) -> String {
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
