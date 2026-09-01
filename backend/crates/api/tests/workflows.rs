//! The container: created by the push, listed with what is live.
//!
//! The sentence being checked is the one a customer says on their first day:
//! "I pushed a file and the workflow was there". Before this, `workflows` rows
//! only ever appeared in test fixtures, so a first `promote` answered `404` for
//! a version that had certainly been stored — the two halves of the same
//! deploy disagreeing about whether the workflow existed.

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
use uuid::Uuid;

const TEST_DB: &str = "trazium_workflows_test";

fn workflow(name: &str, trigger: &str) -> String {
    format!("version: 1\nname: {name}\nnodes:\n  - id: start\n    type: {trigger}\n")
}

#[tokio::test]
async fn a_push_creates_the_workflow_it_names() {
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
        sqlx::query_scalar("INSERT INTO orgs (name, slug) VALUES ('A','wf-a') RETURNING id")
            .fetch_one(&owner)
            .await
            .expect("org");
    let token = seed_token(&owner, org, &["read", "write", "deploy"]).await;
    owner.close().await;

    let app = router(&app_url);

    // ------------------------------------------- nothing, said as nothing
    let (status, body) = call(&app, "GET", "/v1/workflows", Some(&token), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_array().expect("list").len(), 0);

    // ------------------------------------------------------- the push
    let (status, _) = call(
        &app,
        "POST",
        "/v1/definitions",
        Some(&token),
        Some(&workflow("CV screening", "trigger.webhook")),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    let (status, body) = call(&app, "GET", "/v1/workflows", Some(&token), None).await;
    assert_eq!(status, StatusCode::OK);
    let list = body.as_array().expect("list");
    assert_eq!(list.len(), 1, "the push created the container: {body}");
    assert_eq!(list[0]["slug"], "cv-screening");
    assert_eq!(list[0]["name"], "CV screening");
    assert_eq!(
        list[0]["trigger"], "webhook",
        "the badge is read from the graph, not asked for separately"
    );
    assert_eq!(list[0]["runs24h"], 0);
    assert!(list[0]["lastRunAt"].is_null());
    assert_eq!(
        list[0]["refs"],
        json!({}),
        "pushed is not deployed, and the empty map says so"
    );

    /* And the point of all of it: the promotion that used to 404 because the
    container the push named had never been written. */
    let (status, body) = call(&app, "GET", "/v1/definitions", Some(&token), None).await;
    assert_eq!(status, StatusCode::OK);
    let hash = body[0]["defHash"].as_str().expect("hash").to_string();
    let (status, _) = call(
        &app,
        "PUT",
        "/v1/workflows/cv-screening/refs/prod",
        Some(&token),
        Some(&json!({ "defHash": hash }).to_string()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "a pushed workflow is promotable");

    let (_, body) = call(
        &app,
        "GET",
        "/v1/workflows/cv-screening",
        Some(&token),
        None,
    )
    .await;
    assert_eq!(body["refs"]["prod"], hash, "what is live, on the container");

    // A second push of a changed graph is a new version, not a new workflow.
    let (status, _) = call(
        &app,
        "POST",
        "/v1/definitions",
        Some(&token),
        Some(&workflow("CV screening", "trigger.cron")),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let (_, body) = call(&app, "GET", "/v1/workflows", Some(&token), None).await;
    assert_eq!(body.as_array().expect("list").len(), 1);
    assert_eq!(
        body[0]["trigger"], "cron",
        "how it starts is a fact about the graph, and follows the file"
    );
    assert_eq!(
        body[0]["name"], "CV screening",
        "the label is the organisation's; a push does not rewrite it"
    );
    assert_eq!(
        body[0]["refs"]["prod"], hash,
        "and the pointer stays where it was put"
    );

    // ------------------------------------------------------ the canvas
    let (status, body) = call(
        &app,
        "POST",
        "/v1/workflows",
        Some(&token),
        Some(&json!({"name": "Interview notes", "description": "d"}).to_string()),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["slug"], "interview-notes");
    assert_eq!(body["trigger"], "manual");

    let (status, _) = call(
        &app,
        "POST",
        "/v1/workflows",
        Some(&token),
        Some(&json!({"name": "interview notes"}).to_string()),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CONFLICT,
        "a create never adopts somebody else's history"
    );

    let (status, _) = call(
        &app,
        "POST",
        "/v1/workflows",
        Some(&token),
        Some(&json!({"name": "···"}).to_string()),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "a name a URL cannot carry");

    // -------------------------------------------------------- the draft
    let (status, _) = call(
        &app,
        "GET",
        "/v1/workflows/interview-notes/draft",
        Some(&token),
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "nothing saved is not an empty graph"
    );

    let draft = json!({"version": 1, "name": "Interview notes", "nodes": [], "edges": []});
    let (status, body) = call(
        &app,
        "PUT",
        "/v1/workflows/interview-notes/draft",
        Some(&token),
        Some(&draft.to_string()),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["revision"], 1, "a save is a revision, counted");

    let (status, body) = call(
        &app,
        "GET",
        "/v1/workflows/interview-notes/draft",
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, draft, "what went in is what comes back");

    let (_, body) = call(
        &app,
        "PUT",
        "/v1/workflows/nothing-like-this/draft",
        Some(&token),
        Some(&draft.to_string()),
    )
    .await;
    assert_eq!(body["code"], "not_found", "no draft without a workflow");

    // A draft is not a version: nothing was hashed by saving one.
    let (_, body) = call(&app, "GET", "/v1/definitions", Some(&token), None).await;
    assert_eq!(
        body.as_array().expect("versions").len(),
        2,
        "two pushes, and the draft is not among them"
    );
}

fn router(app_url: &str) -> Router {
    api::router(AppState {
        metrics: Arc::new(api::observe::Metrics::default()),
        pool: api::db::connect(app_url),
        limits: Arc::new(RateLimiter::per_minute(10_000)),
        sources: Arc::new(RateLimiter::per_minute(1_000_000)),
        workos: api::workos::Workos::from_env(),
        payloads: Arc::new(trazium_core::payload::PayloadStore::Fs(
            trazium_core::payload::FsStore::new(std::env::temp_dir().join("trazium-wf-test")),
        )),
    })
}

async fn call(
    app: &Router,
    method: &str,
    uri: &str,
    token: Option<&str>,
    body: Option<&str>,
) -> (StatusCode, Value) {
    let mut req = Request::builder().method(method).uri(uri);
    if let Some(token) = token {
        req = req.header("authorization", format!("Bearer {token}"));
    }
    let req = match body {
        Some(b) => req
            .header("content-type", "application/json")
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
