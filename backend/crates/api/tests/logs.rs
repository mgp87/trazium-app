//! The chain across every run.
//!
//! Two things are worth proving here, and the second is the reason this file
//! exists rather than a handful of assertions bolted onto the runs test.
//!
//! The filters have to narrow honestly — a log view that silently ignores a
//! filter is worse than one that has none, because somebody will conclude from
//! an empty screen that nothing happened.
//!
//! And the pagination has to be lossless. Events written in the same
//! microsecond are ordinary: a step completing and the run completing after it
//! land together often enough that a cursor carrying only a timestamp will
//! eventually drop one, or repeat it, at a page boundary. That is a bug you
//! cannot see — the page looks fine, and one line is simply not in it — so it
//! is provoked here on purpose, with every event sharing one instant and a
//! page size of one.

use std::sync::Arc;

use api::auth::{AppState, RateLimiter, mint};
use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode},
};
use chrono::{TimeZone, Utc};
use serde_json::Value;
use sqlx::PgPool;
use tower::ServiceExt;
use trazium_core::payload::PayloadStore;
use uuid::Uuid;

const TEST_DB: &str = "trazium_logs_test";

#[tokio::test]
async fn the_log_reads_across_runs_and_loses_nothing() {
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
        sqlx::query_scalar("INSERT INTO orgs (name, slug) VALUES ('Acme','logs') RETURNING id")
            .fetch_one(&db)
            .await
            .expect("org");
    for (slug, name) in [("screening", "Screening"), ("billing", "Billing")] {
        sqlx::query(
            "INSERT INTO workflows (org_id, slug, name, created_by, updated_by)
             VALUES ($1, $2, $3, 'test', 'test')",
        )
        .bind(org)
        .bind(slug)
        .bind(name)
        .execute(&db)
        .await
        .expect("workflow");
    }

    /* Three runs across two workflows and two environments, one of them with a
    chain that does not add up. Written directly: this test is about reading
    the log, and an engine that had to produce every case would be a slower
    way of arranging the same rows. */
    let hash = "a".repeat(64);
    /* A run pins the version it executed, so the version has to exist. */
    sqlx::query(
        "INSERT INTO definitions (org_id, def_hash, content, created_by)
         VALUES ($1, $2, '{}'::jsonb, 'test')",
    )
    .bind(org)
    .bind(&hash)
    .execute(&db)
    .await
    .expect("definition");

    let screening = run(&db, org, "screening", "prod", "completed", None).await;
    let billing = run(&db, org, "billing", "staging", "failed", None).await;
    let tampered = run(&db, org, "screening", "prod", "completed", Some(7)).await;

    /* Every event in one microsecond. A cursor carrying only a timestamp
    cannot page through this without dropping a row or repeating one — which
    is exactly the failure that never shows up on screen. */
    let instant = Utc.with_ymd_and_hms(2026, 8, 20, 9, 30, 0).unwrap();
    let mut written = Vec::new();
    for (run_id, types) in [
        (screening, ["run.started", "step.started", "step.completed"]),
        (billing, ["run.started", "step.started", "step.failed"]),
        (tampered, ["run.started", "step.started", "run.completed"]),
    ] {
        for (seq, event_type) in types.iter().enumerate() {
            let seq = seq as i64 + 1;
            sqlx::query(
                "INSERT INTO events (org_id, run_id, seq, event_type, actor, node,
                                     payload, payload_hash, payload_bytes,
                                     prev_hash, event_hash, created_at)
                 VALUES ($1, $2, $3, $4, $5, $6, '{}'::jsonb, $7, 2, $8, $9, $10)",
            )
            .bind(org)
            .bind(run_id)
            .bind(seq)
            .bind(event_type)
            /* Not a name spelled in hex. `ada` is four hex digits, so it
            matches a random run id often enough to make this test flake —
            which it did, and which is exactly the kind of coincidence a
            substring search over ids invites. */
            .bind(if seq == 1 { "user:zoya" } else { "runtime" })
            .bind((seq > 1).then_some("score"))
            .bind(&hash)
            .bind("—")
            .bind(format!("{seq:064}"))
            .bind(instant)
            .execute(&db)
            .await
            .expect("event");
            written.push((run_id, seq));
        }
    }

    let store = Arc::new(PayloadStore::Fs(trazium_core::payload::FsStore::new(
        std::env::temp_dir().join(format!("trazium-logs-{}", Uuid::new_v4())),
    )));
    let pool = api::db::connect(&app_url);
    let app = router(&pool, store);
    let key = seed_key(&db, org, &["read"]).await;

    // --------------------------------------------------- 1. the whole log
    let (status, body) = call(&app, "GET", "/v1/logs", &key).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let lines = body["lines"].as_array().expect("lines");
    assert_eq!(lines.len(), 9, "every event across every run: {body}");
    assert!(
        body["nextBefore"].is_null(),
        "a short page is the end of the log"
    );

    /* Each line carries its run's workflow and environment, so a log reads
    without opening anything. */
    let first = &lines[0];
    assert!(first["workflow"].is_string() && first["workflowName"].is_string());
    assert!(first["env"].is_string() && first["runState"].is_string());
    assert!(
        first["payload"].is_null(),
        "a log lists what happened, not what it carried: {first}"
    );

    // ------------------------------------------------------- 2. the filters
    for (query, expected, what) in [
        ("workflow=screening", 6, "one workflow"),
        ("env=staging", 3, "one environment"),
        ("type=step.started", 3, "one event type"),
        ("divergedOnly=true", 3, "only a chain that does not add up"),
        ("q=zoya", 3, "the actor"),
        ("q=score", 6, "the node"),
        ("workflow=screening&type=run.started", 2, "two together"),
        (
            "workflow=billing&env=prod",
            0,
            "and a pair that matches nothing",
        ),
    ] {
        let (_, body) = call(&app, "GET", &format!("/v1/logs?{query}"), &key).await;
        assert_eq!(
            body["lines"].as_array().map(Vec::len),
            Some(expected),
            "{what} ({query}): {body}"
        );
    }

    /* A run id searches too, which is how somebody arrives from a support
    mail — whole, or the first characters the app showed them. */
    let (_, body) = call(&app, "GET", &format!("/v1/logs?q={billing}"), &key).await;
    assert_eq!(body["lines"].as_array().map(Vec::len), Some(3));

    let prefix = &billing.to_string()[..8];
    let (_, body) = call(&app, "GET", &format!("/v1/logs?q={prefix}"), &key).await;
    assert_eq!(body["lines"].as_array().map(Vec::len), Some(3), "{body}");

    /* By prefix, not by substring: a uuid is hex, so a word made of hex digits
    appears inside unrelated ids often enough to be a nuisance. */
    let tail = &billing.to_string()[24..];
    let (_, body) = call(&app, "GET", &format!("/v1/logs?q={tail}"), &key).await;
    assert_eq!(
        body["lines"].as_array().map(Vec::len),
        Some(0),
        "the end of an id is not a search for it: {body}"
    );

    // ------------------------------------- 3. paging through one microsecond
    let mut seen: Vec<(String, i64)> = Vec::new();
    let mut cursor: Option<String> = None;
    for _ in 0..12 {
        let uri = match &cursor {
            Some(before) => format!("/v1/logs?limit=1&before={}", urlencoding(before)),
            None => "/v1/logs?limit=1".to_string(),
        };
        let (status, body) = call(&app, "GET", &uri, &key).await;
        assert_eq!(status, StatusCode::OK, "{body}");

        for line in body["lines"].as_array().expect("lines") {
            seen.push((
                line["runId"].as_str().unwrap_or_default().to_string(),
                line["seq"].as_i64().unwrap_or_default(),
            ));
        }
        match body["nextBefore"].as_str() {
            Some(next) => cursor = Some(next.to_string()),
            None => break,
        }
    }

    assert_eq!(
        seen.len(),
        9,
        "every event, exactly once, one page at a time: {seen:?}"
    );
    let mut unique = seen.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), 9, "and none of them twice: {seen:?}");
    for (run_id, seq) in &written {
        assert!(
            seen.contains(&(run_id.to_string(), *seq)),
            "{run_id} seq {seq} fell through a page boundary"
        );
    }

    // ------------------------------------------------------ 4. what it refuses
    let (status, body) = call(&app, "GET", "/v1/logs?before=yesterday", &key).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");

    /* Another tenant's log is not this tenant's log. RLS decides it, and the
    answer is an empty page rather than a refusal — there is nothing here to
    refuse access to. */
    let other: Uuid =
        sqlx::query_scalar("INSERT INTO orgs (name, slug) VALUES ('Other','logs-o') RETURNING id")
            .fetch_one(&db)
            .await
            .expect("org");
    let intruder = seed_key(&db, other, &["read"]).await;
    let (status, body) = call(&app, "GET", "/v1/logs", &intruder).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["lines"].as_array().map(Vec::len), Some(0), "{body}");

    db.close().await;
}

/// Percent-encode what a cursor contains: `+` in a timestamp is a space in a
/// query string, and a test that did not encode it would be testing the
/// parser's tolerance rather than the pagination.
fn urlencoding(raw: &str) -> String {
    raw.chars()
        .map(|c| match c {
            '+' => "%2B".to_string(),
            ':' => "%3A".to_string(),
            '|' => "%7C".to_string(),
            other => other.to_string(),
        })
        .collect()
}

async fn run(
    db: &PgPool,
    org: Uuid,
    workflow: &str,
    env: &str,
    state: &str,
    diverges_at: Option<i64>,
) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO runs (org_id, workflow_slug, env_slug, def_hash, state, trigger,
                           chain_ok, diverges_at)
         VALUES ($1, $2, $3, $4, $5::run_state, 'manual', $6, $7)
         RETURNING id",
    )
    .bind(org)
    .bind(workflow)
    .bind(env)
    .bind("a".repeat(64))
    .bind(state)
    .bind(diverges_at.map(|_| false))
    .bind(diverges_at)
    .fetch_one(db)
    .await
    .expect("run")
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

async fn call(app: &Router, method: &str, uri: &str, token: &str) -> (StatusCode, Value) {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", format!("Bearer {token}"))
        .body(Body::empty())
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
