//! Promotion: the pointer moves, and the move is in the chain.
//!
//! What is being checked is the sentence a customer would say out loud —
//! "production runs this version, it was moved there by that actor at that
//! time, and here is where it was before" — and that every part of it survives
//! a rollback, because a rollback is a deploy pointed backwards.

use std::sync::Arc;

use api::{
    auth::{AppState, RateLimiter, mint},
    refs::control_run,
};
use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode},
};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

const TEST_DB: &str = "trazium_refs_test";

fn workflow(name: &str, node: &str) -> String {
    format!(
        "version: 1\nname: {name}\nnodes:\n  - id: {node}\n    type: trigger.manual\n    position: {{ x: 0, y: 0 }}\n"
    )
}

#[tokio::test]
async fn production_is_a_pointer_and_moving_it_is_evidence() {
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
        sqlx::query_scalar("INSERT INTO orgs (name, slug) VALUES ('A','refs-a') RETURNING id")
            .fetch_one(&owner)
            .await
            .expect("org");

    /* Nobody created these: the trigger did, when the org row appeared. An
    organisation that cannot promote anything on its first day would be a
    product with a manual step hidden in it. */
    let seeded: Vec<String> =
        sqlx::query_scalar("SELECT slug FROM environments WHERE org_id = $1 ORDER BY rank")
            .bind(org)
            .fetch_all(&owner)
            .await
            .expect("environments");
    assert_eq!(seeded, vec!["draft", "prod"], "the mandatory two, seeded");

    sqlx::query(
        "INSERT INTO workflows (org_id, slug, name, created_by, updated_by)
         VALUES ($1, 'screening', 'Screening', 'test', 'test')",
    )
    .bind(org)
    .execute(&owner)
    .await
    .expect("workflow");
    sqlx::query(
        "INSERT INTO environments (org_id, slug, name, rank, kind, mandatory, description)
         VALUES ($1, 'staging', 'Staging', 50, 'standard', false, '')",
    )
    .bind(org)
    .execute(&owner)
    .await
    .expect("staging");

    let deployer = seed_token(&owner, org, &["read", "write", "deploy"]).await;
    let pusher = seed_token(&owner, org, &["read", "write"]).await;
    owner.close().await;

    let app = router(&app_url);

    // Two versions to move between.
    let (_, body) = call(
        &app,
        "POST",
        "/v1/definitions",
        Some(&pusher),
        Some(&workflow("screening", "start")),
    )
    .await;
    let v1 = body["defHash"].as_str().expect("v1").to_string();
    let (_, body) = call(
        &app,
        "POST",
        "/v1/definitions",
        Some(&pusher),
        Some(&workflow("screening", "begin")),
    )
    .await;
    let v2 = body["defHash"].as_str().expect("v2").to_string();
    assert_ne!(v1, v2);

    // ------------------------------------------------- nothing is live yet
    let (status, body) = call(
        &app,
        "GET",
        "/v1/workflows/screening/refs",
        Some(&pusher),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let stages = body.as_array().expect("stages");
    assert_eq!(
        stages
            .iter()
            .map(|s| s["env"].as_str().unwrap())
            .collect::<Vec<_>>(),
        vec!["staging", "prod"],
        "every promotable stage, in rank order, draft excluded"
    );
    assert!(
        stages.iter().all(|s| s["hash"].is_null()),
        "a stage that has never held anything says so rather than vanishing"
    );

    // ------------------------------------------------------------ promote
    let (status, _) = call(
        &app,
        "PUT",
        "/v1/workflows/screening/refs/prod",
        Some(&pusher),
        Some(&json!({ "defHash": v1 }).to_string()),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "pushing a definition and deciding what is live are different powers"
    );

    let (status, body) = promote(&app, &deployer, "prod", &v1).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["hash"], v1);
    assert!(body["previousHash"].is_null(), "nothing was there before");
    assert!(
        body["updatedBy"]
            .as_str()
            .unwrap_or_default()
            .starts_with("token:"),
        "the pointer records who moved it: {body}"
    );

    // ------------------------------------------------ the event, in the chain
    let control = control_run(org);
    let (status, body) = call(
        &app,
        "GET",
        &format!("/v1/runs/{control}/events"),
        Some(&deployer),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let events = body["events"].as_array().expect("events").clone();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["type"], "ref.updated");
    assert_eq!(events[0]["payload"]["workflow"], "screening");
    assert_eq!(events[0]["payload"]["env"], "prod");
    assert!(events[0]["payload"]["from"].is_null());
    assert_eq!(events[0]["payload"]["to"], v1);
    assert_eq!(
        events[0]["actor"], body["events"][0]["actor"],
        "the actor is the token that did it, not a service account"
    );

    // The promotion history is a chain, so it verifies like any other run.
    let (status, verified) = call(
        &app,
        "POST",
        &format!("/v1/runs/{control}/verify"),
        Some(&deployer),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(verified["exitCode"], 0, "{verified}");

    // ------------------------------------------------------ a second move
    let (_, body) = promote(&app, &deployer, "prod", &v2).await;
    assert_eq!(body["hash"], v2);
    assert_eq!(
        body["previousHash"], v1,
        "the pointer remembers where it was"
    );

    // Promoting what is already live is quiet: no second event.
    let (status, _) = promote(&app, &deployer, "prod", &v2).await;
    assert_eq!(status, StatusCode::OK);

    // --------------------------------------------------------- rollback
    let (_, body) = promote(&app, &deployer, "prod", &v1).await;
    assert_eq!(
        body["hash"], v1,
        "a rollback is a promotion pointed backwards"
    );
    assert_eq!(body["previousHash"], v2);

    let (_, body) = call(
        &app,
        "GET",
        &format!("/v1/runs/{control}/events"),
        Some(&deployer),
        None,
    )
    .await;
    let events = body["events"].as_array().expect("events").clone();
    assert_eq!(
        events.len(),
        3,
        "deploy, deploy, rollback — the redeploy is not one"
    );
    assert_eq!(events[2]["payload"]["from"], v2);
    assert_eq!(events[2]["payload"]["to"], v1);

    let (_, verified) = call(
        &app,
        "POST",
        &format!("/v1/runs/{control}/verify"),
        Some(&deployer),
        None,
    )
    .await;
    assert_eq!(verified["exitCode"], 0, "the history still verifies");

    // ------------------------------------------------------- refusals
    let (status, body) = promote(&app, &deployer, "prod", &"0".repeat(64)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        body["message"]
            .as_str()
            .unwrap_or_default()
            .contains("push it before"),
        "{body}"
    );

    let (status, body) = promote(&app, &deployer, "invented", &v1).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        body["message"]
            .as_str()
            .unwrap_or_default()
            .contains("no environment")
    );

    let (status, body) = promote(&app, &deployer, "draft", &v1).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        body["message"]
            .as_str()
            .unwrap_or_default()
            .contains("not somewhere to promote into"),
        "{body}"
    );

    let (status, _) = call(
        &app,
        "PUT",
        "/v1/workflows/nothing-like-this/refs/prod",
        Some(&deployer),
        Some(&json!({ "defHash": v1 }).to_string()),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // ---------------------------------------------------- the org-wide view
    let (status, body) = call(&app, "GET", "/v1/refs", Some(&pusher), None).await;
    assert_eq!(status, StatusCode::OK);
    let all = body.as_array().expect("refs");
    assert_eq!(all.len(), 1, "one workflow, one stage holding something");
    assert_eq!(all[0]["workflow"], "screening");
    assert_eq!(all[0]["env"], "prod");
    assert_eq!(all[0]["hash"], v1);

    let (status, body) = call(&app, "GET", "/v1/environments", Some(&pusher), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body.as_array()
            .unwrap()
            .iter()
            .map(|e| e["slug"].as_str().unwrap())
            .collect::<Vec<_>>(),
        vec!["draft", "staging", "prod"],
        "in promotion order, the customer's own pipeline"
    );

    // -------------------------------------------- a stage in the middle
    /* Ranks are an order rather than an index. Staging was seeded at 50 and
    prod at 100 — inserting after staging puts the new stage between them, and
    the pipeline comes back renumbered from zero with the gaps gone. */
    let admin = seed_token(&owner_again(&owner_url).await, org, &["admin"]).await;
    let (status, added) = call(
        &app,
        "POST",
        "/v1/environments",
        Some(&admin),
        Some(
            &json!({"name": "Canary", "kind": "protected", "afterRank": 50, "description": "d"})
                .to_string(),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{added}");
    assert_eq!(added["slug"], "canary");

    let (_, body) = call(&app, "GET", "/v1/environments", Some(&pusher), None).await;
    let stages: Vec<(&str, i64)> = body
        .as_array()
        .unwrap()
        .iter()
        .map(|e| (e["slug"].as_str().unwrap(), e["rank"].as_i64().unwrap()))
        .collect();
    assert_eq!(
        stages,
        vec![("draft", 0), ("staging", 1), ("canary", 2), ("prod", 3)],
        "renumbered from zero, in the order somebody described"
    );

    let (status, _) = call(
        &app,
        "POST",
        "/v1/environments",
        Some(&admin),
        Some(&json!({"name": "canary", "kind": "standard", "afterRank": 0}).to_string()),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    let (status, _) = call(
        &app,
        "POST",
        "/v1/environments",
        Some(&admin),
        Some(&json!({"name": "Sketch", "kind": "draft", "afterRank": 0}).to_string()),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "there is one draft and it is seeded"
    );
}

/// A second owner connection, for a token minted after the first was closed.
async fn owner_again(url: &str) -> PgPool {
    PgPool::connect(url).await.expect("connect owner")
}

async fn promote(app: &Router, token: &str, env: &str, hash: &str) -> (StatusCode, Value) {
    call(
        app,
        "PUT",
        &format!("/v1/workflows/screening/refs/{env}"),
        Some(token),
        Some(&json!({ "defHash": hash }).to_string()),
    )
    .await
}

fn router(app_url: &str) -> Router {
    api::router(AppState {
        metrics: Arc::new(api::observe::Metrics::default()),
        pool: api::db::connect(app_url),
        limits: Arc::new(RateLimiter::per_minute(10_000)),
        // No throttle in tests: they are one caller by definition.
        sources: Arc::new(RateLimiter::per_minute(1_000_000)),
        workos: api::workos::Workos::from_env(),
        payloads: Arc::new(trazium_core::payload::PayloadStore::Fs(
            trazium_core::payload::FsStore::new(std::env::temp_dir().join("trazium-refs-test")),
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
