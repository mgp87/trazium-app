//! What an organisation actually ran.
//!
//! The figures are counted from rows, so the test writes rows and counts them
//! back. What it is really guarding is the shape of the answer:
//!
//!   - every interval in the window appears, including the ones nothing
//!     happened in. A chart that omits its empty hours lies about the shape of
//!     a day, and the omission is invisible — the line simply looks smoother;
//!   - the slices add up to the whole. A rollup whose shares do not sum to one
//!     is a rollup that dropped a row somewhere;
//!   - percentiles come from completed runs only, because a run still going
//!     has no duration and counting it as zero would flatter every latency
//!     figure on the page;
//!   - and there is no money in it. Nothing here knows what a model costs.

use std::sync::Arc;

use api::auth::{AppState, RateLimiter, mint};
use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode},
};
use chrono::{Duration, Utc};
use serde_json::Value;
use sqlx::PgPool;
use tower::ServiceExt;
use trazium_core::payload::PayloadStore;
use uuid::Uuid;

const TEST_DB: &str = "trazium_usage_test";

#[tokio::test]
async fn usage_counts_rows_and_invents_nothing() {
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
        sqlx::query_scalar("INSERT INTO orgs (name, slug) VALUES ('Acme','usage') RETURNING id")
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
    let hash = "a".repeat(64);
    sqlx::query(
        "INSERT INTO definitions (org_id, def_hash, content, created_by)
         VALUES ($1, $2, '{}'::jsonb, 'test')",
    )
    .bind(org)
    .bind(&hash)
    .execute(&db)
    .await
    .expect("definition");

    /* Six runs over the last three days: four screening, two billing; one
    failed, one still running, one with a chain that does not add up. */
    let now = Utc::now();
    let runs = [
        (
            "screening",
            "prod",
            "completed",
            Some(1_200_i64),
            Some(true),
            300_i64,
            6,
        ),
        (
            "screening",
            "prod",
            "completed",
            Some(3_400),
            Some(true),
            900,
            6,
        ),
        ("screening", "prod", "failed", Some(800), None, 0, 30),
        (
            "screening",
            "staging",
            "completed",
            Some(2_000),
            Some(false),
            150,
            30,
        ),
        ("billing", "prod", "completed", Some(600), None, 0, 54),
        ("billing", "prod", "running", None, None, 0, 2),
    ];
    let mut ids = Vec::new();
    for (workflow, env, state, duration, chain_ok, tokens, hours_ago) in runs {
        let started = now - Duration::hours(hours_ago);
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO runs (org_id, workflow_slug, env_slug, def_hash, state, trigger,
                               started_at, ended_at, duration_ms, chain_ok, diverges_at, tokens)
             VALUES ($1, $2, $3, $4, $5::run_state, 'manual', $6, $7, $8, $9, $10, $11)
             RETURNING id",
        )
        .bind(org)
        .bind(workflow)
        .bind(env)
        .bind(&hash)
        .bind(state)
        .bind(started)
        .bind(duration.map(|ms| started + Duration::milliseconds(ms)))
        .bind(duration)
        .bind(chain_ok)
        .bind(chain_ok.and_then(|ok| (!ok).then_some(4_i64)))
        .bind(tokens)
        .fetch_one(&db)
        .await
        .expect("run");
        ids.push(id);
    }

    /* Two model calls, which is where the token split comes from. The runs'
    own totals were written the same way the engine writes them: the sum. */
    for (run_id, model, input, output) in [
        (ids[0], "claude-sonnet-4-5", 200_i64, 100_i64),
        (ids[1], "claude-sonnet-4-5", 600, 300),
    ] {
        sqlx::query(
            "INSERT INTO events (org_id, run_id, seq, event_type, actor, node, payload,
                                 payload_hash, payload_bytes, prev_hash, event_hash)
             VALUES ($1, $2, 1, 'llm.called', 'runtime', 'score',
                     jsonb_build_object('model', $3::text, 'provider', 'anthropic',
                                        'input_tokens', $4::bigint,
                                        'output_tokens', $5::bigint),
                     $6, 2, '—', $7)",
        )
        .bind(org)
        .bind(run_id)
        .bind(model)
        .bind(input)
        .bind(output)
        .bind(&hash)
        .bind(format!("{run_id}"))
        .execute(&db)
        .await
        .expect("event");
    }

    let store = Arc::new(PayloadStore::Fs(trazium_core::payload::FsStore::new(
        std::env::temp_dir().join(format!("trazium-usage-{}", Uuid::new_v4())),
    )));
    let pool = api::db::connect(&app_url);
    let app = router(&pool, store);
    let key = seed_key(&db, org, &["read"]).await;

    // ---------------------------------------------------------- the window
    let (status, body) = call(&app, "/v1/usage?range=7d", &key).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["range"], "7d");
    assert_eq!(body["grain"], "day");

    let buckets = body["buckets"].as_array().expect("buckets");
    assert_eq!(
        buckets.len(),
        8,
        "seven days, both ends included: {}",
        buckets.len()
    );
    assert!(
        buckets.iter().any(|b| b["runs"].as_i64() == Some(0)),
        "the empty days are in the series — a chart that omits them lies about \
         the shape of a week"
    );
    let charted: i64 = buckets.iter().filter_map(|b| b["runs"].as_i64()).sum();
    assert_eq!(charted, 6, "and every run is in exactly one of them");

    // ---------------------------------------------------------- the totals
    let totals = &body["totals"];
    assert_eq!(totals["runs"], 6);
    assert_eq!(totals["failed"], 1);
    assert_eq!(totals["verified"], 3, "chain_ok is set on three of them");
    assert_eq!(totals["divergences"], 1);
    assert_eq!(totals["tokensIn"], 800);
    assert_eq!(totals["tokensOut"], 400);

    /* Percentiles over the runs that finished. The one still running has no
    duration, and counting it as zero would flatter every latency figure on
    the page. */
    assert_eq!(totals["p50Ms"], 1_200);
    assert_eq!(totals["p95Ms"], 3_400);

    // ---------------------------------------------------------- the slices
    let by_workflow = body["byWorkflow"].as_array().expect("byWorkflow");
    assert_eq!(by_workflow.len(), 2);
    assert_eq!(by_workflow[0]["key"], "screening");
    assert_eq!(by_workflow[0]["runs"], 4);
    assert_eq!(
        by_workflow[0]["label"], "Screening",
        "a slice carries the name a person gave the workflow: {by_workflow:?}"
    );
    let share: f64 = by_workflow.iter().filter_map(|s| s["share"].as_f64()).sum();
    assert!(
        (share - 1.0).abs() < 1e-9,
        "the shares are of the whole, so they sum to it: {share}"
    );

    let by_env = body["byEnvironment"].as_array().expect("byEnvironment");
    assert_eq!(by_env.len(), 2);
    let by_trigger = body["byTrigger"].as_array().expect("byTrigger");
    assert_eq!(by_trigger.len(), 1, "everything here was started by hand");

    // ---------------------------------------------------------- the models
    let models = body["models"].as_array().expect("models");
    assert_eq!(models.len(), 1);
    assert_eq!(models[0]["model"], "claude-sonnet-4-5");
    assert_eq!(models[0]["provider"], "anthropic");
    assert_eq!(models[0]["calls"], 2);
    assert_eq!(models[0]["tokensIn"], 800);
    assert_eq!(models[0]["avgOutPerCall"], 200);

    /* And no money anywhere in it. Nothing in this schema knows what a model
    costs, and a zero in a cost column reads as free. */
    let rendered = body.to_string();
    for absent in ["cost", "usd", "price"] {
        assert!(
            !rendered.to_lowercase().contains(absent),
            "usage reports what ran, not what it cost — `{absent}` is in the answer"
        );
    }

    // ----------------------------------------------------------- the ranges
    let (_, day) = call(&app, "/v1/usage?range=24h", &key).await;
    assert_eq!(day["grain"], "hour");
    assert_eq!(day["buckets"].as_array().map(Vec::len), Some(25));
    assert_eq!(
        day["totals"]["runs"], 3,
        "only what started in the last day: {day}"
    );

    let (status, body) = call(&app, "/v1/usage?range=all-time", &key).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");

    /* Another tenant counts their own rows, which are none. RLS decides it,
    and an empty answer is the honest one rather than a refusal. */
    let other: Uuid =
        sqlx::query_scalar("INSERT INTO orgs (name, slug) VALUES ('Other','usage-o') RETURNING id")
            .fetch_one(&db)
            .await
            .expect("org");
    let intruder = seed_key(&db, other, &["read"]).await;
    let (_, body) = call(&app, "/v1/usage?range=7d", &intruder).await;
    assert_eq!(body["totals"]["runs"], 0, "{body}");
    assert_eq!(body["models"].as_array().map(Vec::len), Some(0));

    // -------------------------------------------------------- the overview
    /* One run parked on a decision, so "awaiting" is a row rather than a
    guess, and one project holding only screening, so a scope can be seen to
    narrow rather than merely to be accepted. */
    sqlx::query(
        "INSERT INTO approvals (org_id, run_id, seq, workflow_slug, env_slug, node, question)
         VALUES ($1, $2, 1, 'screening', 'prod', 'sign_off', 'ship it?')",
    )
    .bind(org)
    .bind(ids[0])
    .execute(&db)
    .await
    .expect("approval");

    let project: Uuid = sqlx::query_scalar(
        "INSERT INTO projects (org_id, slug, name, created_by, updated_by)
         VALUES ($1, 'hiring', 'Hiring', 'test', 'test') RETURNING id",
    )
    .bind(org)
    .fetch_one(&db)
    .await
    .expect("project");
    sqlx::query("UPDATE workflows SET project_id = $2 WHERE org_id = $1 AND slug = 'screening'")
        .bind(org)
        .bind(project)
        .execute(&db)
        .await
        .expect("filed");

    let (status, body) = call(&app, "/v1/overview", &key).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["runs24h"], 3, "{body}");
    assert_eq!(body["failures24h"], 0, "the failure was thirty hours ago");
    assert_eq!(body["awaitingApproval"], 1);
    assert_eq!(body["verified"], 2, "chains walked and found sound");
    assert_eq!(body["divergences"], 1);
    assert_eq!(body["tokens30d"], 1_350);
    assert!(
        body.get("spendUsd30d").is_none(),
        "no money here either: nothing knows what a model costs — {body}"
    );

    let (_, scoped) = call(&app, "/v1/overview?project=hiring", &key).await;
    assert_eq!(
        scoped["runs24h"], 2,
        "the project's own runs, billing's excluded: {scoped}"
    );

    let (status, body) = call(&app, "/v1/overview/activity", &key).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let hours = body.as_array().expect("hours");
    assert_eq!(hours.len(), 24, "a day, including the hours nothing ran in");
    assert_eq!(hours[0]["hour"], 0);
    assert_eq!(hours[23]["hour"], 23);
    assert_eq!(
        hours
            .iter()
            .map(|h| h["total"].as_i64().unwrap())
            .sum::<i64>(),
        3,
        "the same three runs the overview counted: {body}"
    );

    // ---------------------------------------------------------- the limits
    let (status, body) = call(&app, "/v1/org/limits", &key).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    /* Counted from the runs rather than kept in a column — so the expectation
    is counted the same way. The seeded runs straddle a month boundary on the
    first days of one, and a hard 6 here would be a test that fails for two
    days in twelve. */
    let this_month: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM runs
          WHERE org_id = $1 AND started_at >= date_trunc('month', now())",
    )
    .bind(org)
    .fetch_one(&db)
    .await
    .expect("count");
    assert_eq!(
        body["runsThisMonth"]["used"].as_i64().unwrap(),
        this_month,
        "counted from the runs rather than kept in a column: {body}"
    );
    assert_eq!(
        body["runsThisMonth"]["limit"], 10_000,
        "an organisation with no row of its own still has the table's defaults"
    );
    assert_eq!(body["retentionDays"], 90);
    assert_eq!(body["maxSteps"], 500);
    assert_eq!(
        body["concurrency"]["limit"], 5,
        "the table's default, for an organisation with no row of its own"
    );
    assert_eq!(
        body["concurrency"]["used"], 0,
        "a slot is a claimed piece of queued work, and nothing here was queued: {body}"
    );

    db.close().await;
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

async fn call(app: &Router, uri: &str, token: &str) -> (StatusCode, Value) {
    let req = Request::builder()
        .method("GET")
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
