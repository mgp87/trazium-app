//! What `/v1` promises about tokens, checked against a real Postgres and the
//! real router — no mocked pool, no handler called directly.
//!
//! The promises:
//!   1. no token, or a wrong one, is 401 with the uniform error body;
//!   2. scopes are enforced per action — a `read` token cannot write;
//!   3. revocation is immediate: the next request is already refused;
//!   4. a token reads its own organisation and nothing else;
//!   5. the rate limit refuses rather than queues.
//!
//! Skipped when TEST_DATABASE_URL is unset, like the schema tests.

use std::sync::Arc;

use api::auth::{AppState, RateLimiter, mint};
use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode},
};
use serde_json::Value;
use sqlx::PgPool;
use tower::ServiceExt;

const TEST_DB: &str = "trazium_auth_test";

#[tokio::test]
async fn tokens_authenticate_scope_and_revoke() {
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

    // ------------------------------------------------------------- seeding
    let owner = PgPool::connect(&owner_url).await.expect("connect owner");
    let org_a = seed_org(&owner, "Tenant A", "auth-a").await;
    let org_b = seed_org(&owner, "Tenant B", "auth-b").await;

    let reader = seed_token(&owner, &org_a, "reader", &["read"]).await;
    let operator = seed_token(&owner, &org_a, "operator", &["admin"]).await;
    let stranger = seed_token(&owner, &org_b, "stranger", &["read"]).await;
    owner.close().await;

    let app = router(&app_url, 600);

    // ------------------------------------------------- 1. authentication
    let (status, body) = call(&app, "GET", "/v1/me", None, None).await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "no token is not anonymous access"
    );
    assert_eq!(body["code"], "unauthenticated", "the error body is uniform");

    let (status, _) = call(&app, "GET", "/v1/me", Some("trz_api_9f3a_nonsense"), None).await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "an invented token is refused"
    );

    // A real prefix with the wrong secret must not authenticate either: the
    // prefix is an index, not a credential.
    let forged = format!(
        "{}_deadbeef",
        reader.split('_').take(3).collect::<Vec<_>>().join("_")
    );
    let (status, _) = call(&app, "GET", "/v1/me", Some(&forged), None).await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "the prefix alone proves nothing"
    );

    let (status, body) = call(&app, "GET", "/v1/me", Some(&reader), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["org"]["slug"], "auth-a");
    assert_eq!(body["token"]["scopes"][0], "read");

    // -------------------------------------------------------- 2. scopes
    let new_token = serde_json::json!({ "name": "minted", "scopes": ["read"] });
    let (status, body) = call(&app, "POST", "/v1/tokens", Some(&reader), Some(&new_token)).await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "a read token cannot mint tokens"
    );
    assert_eq!(body["code"], "forbidden");
    assert!(
        body["message"]
            .as_str()
            .unwrap_or_default()
            .contains("admin"),
        "the error names the scope that was missing: {body}"
    );

    let (status, body) = call(
        &app,
        "POST",
        "/v1/tokens",
        Some(&operator),
        Some(&new_token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "an admin token can: {body}");
    let minted = body["secret"]
        .as_str()
        .expect("the secret is returned once")
        .to_string();
    let minted_id = body["token"]["id"].as_str().expect("id").to_string();
    assert!(minted.starts_with(&format!("{}_", body["token"]["prefix"].as_str().unwrap())));

    let (status, body) = call(&app, "GET", "/v1/me", Some(&minted), None).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "the minted secret works immediately"
    );
    assert_eq!(body["org"]["slug"], "auth-a");

    // The secret is returned by the call that creates it and never again.
    let (status, body) = call(&app, "GET", "/v1/tokens", Some(&reader), None).await;
    assert_eq!(status, StatusCode::OK);
    let listed = body.as_array().expect("a list of tokens");
    assert!(
        listed
            .iter()
            .all(|t| t.get("secret").is_none() && t.get("tokenHash").is_none()),
        "listing must never carry the secret or its hash: {body}"
    );

    // ---------------------------------------------------- 3. revocation
    let (status, _) = call(
        &app,
        "DELETE",
        &format!("/v1/tokens/{minted_id}"),
        Some(&reader),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "revoking is an admin action");

    let (status, _) = call(
        &app,
        "DELETE",
        &format!("/v1/tokens/{minted_id}"),
        Some(&operator),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = call(&app, "GET", "/v1/me", Some(&minted), None).await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "a revoked token stops working on the very next request: {body}"
    );

    // Revoking it twice is a 404, not a silent success.
    let (status, _) = call(
        &app,
        "DELETE",
        &format!("/v1/tokens/{minted_id}"),
        Some(&operator),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // -------------------------------------------------- 4. one tenant only
    let (_, mine) = call(&app, "GET", "/v1/tokens", Some(&reader), None).await;
    let names: Vec<&str> = mine
        .as_array()
        .expect("list")
        .iter()
        .map(|t| t["name"].as_str().unwrap_or_default())
        .collect();
    assert!(names.contains(&"reader") && names.contains(&"operator"));
    assert!(
        !names.contains(&"stranger"),
        "tenant A must not see tenant B's tokens"
    );

    let (status, body) = call(&app, "GET", "/v1/me", Some(&stranger), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body["org"]["slug"], "auth-b",
        "each token answers for its own org"
    );

    // Tenant B cannot revoke tenant A's token: RLS makes it indistinguishable
    // from a token that never existed.
    let a_token_id = mine.as_array().unwrap()[0]["id"].as_str().unwrap();
    let (status, _) = call(
        &app,
        "DELETE",
        &format!("/v1/tokens/{a_token_id}"),
        Some(&stranger),
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "read scope first, and then it would 404"
    );

    // ----------------------------------------------------- 5. rate limit
    let tight = router(&app_url, 1);
    let (status, _) = call(&tight, "GET", "/v1/me", Some(&reader), None).await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = call(&tight, "GET", "/v1/me", Some(&reader), None).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(body["code"], "rate_limited");

    // Health is not behind the limiter, or a saturated tenant would take the
    // container's health check down with it.
    let (status, _) = call(&tight, "GET", "/v1/health", None, None).await;
    assert_eq!(status, StatusCode::OK);
}

fn router(app_url: &str, per_minute: u32) -> Router {
    api::router(AppState {
        pool: api::db::connect(app_url),
        limits: Arc::new(RateLimiter::per_minute(per_minute)),
        payloads: Arc::new(trazium_core::payload::PayloadStore::Fs(
            trazium_core::payload::FsStore::new(std::env::temp_dir().join("trazium-auth-test")),
        )),
    })
}

/// One request through the real router. Returns the status and the body
/// parsed as JSON (`Value::Null` when the body is not JSON).
async fn call(
    app: &Router,
    method: &str,
    uri: &str,
    token: Option<&str>,
    body: Option<&Value>,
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
    let bytes = axum::body::to_bytes(res.into_body(), 1 << 20)
        .await
        .expect("body");
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn seed_org(owner: &PgPool, name: &str, slug: &str) -> String {
    sqlx::query_scalar("INSERT INTO orgs (name, slug) VALUES ($1, $2) RETURNING id::text")
        .bind(name)
        .bind(slug)
        .fetch_one(owner)
        .await
        .expect("insert org")
}

/// Mints a real token the same way the API does and returns the secret.
async fn seed_token(owner: &PgPool, org: &str, name: &str, scopes: &[&str]) -> String {
    let minted = mint("api");
    sqlx::query(
        "INSERT INTO api_tokens (org_id, name, prefix, token_hash, scopes, created_by)
         VALUES ($1::uuid, $2, $3, $4, $5::text[]::token_scope[], 'test')",
    )
    .bind(org)
    .bind(name)
    .bind(&minted.prefix)
    .bind(&minted.hash)
    .bind(scopes)
    .execute(owner)
    .await
    .expect("insert token");
    minted.secret
}
