//! The key plane: a machine, authenticated by an API key.
//!
//! Checked against a real Postgres and the real router — no mocked pool, no
//! handler called directly. The session plane, and the wall between the two,
//! live in `session.rs`.
//!
//! The promises:
//!   1. no key, or a wrong one, is 401 with the uniform error body;
//!   2. scopes are enforced per action — a `read` key cannot write;
//!   3. revocation is immediate: the next request is already refused;
//!   4. a key reads its own organisation and nothing else;
//!   5. a key cannot manage keys, whatever it holds;
//!   6. the rate limit refuses rather than queues.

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

const DEMO: &str = "version: 1\nname: demo\nnodes:\n  - id: a\n    type: trigger.manual\n";

#[tokio::test]
async fn keys_authenticate_carry_scopes_and_stop_when_revoked() {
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

    let reader = seed_key(&owner, &org_a, "reader", &["read"]).await;
    let writer = seed_key(&owner, &org_a, "writer", &["read", "write"]).await;
    let stranger = seed_key(&owner, &org_b, "stranger", &["read"]).await;

    let app = router(&app_url, 600);

    // ------------------------------------------------- 1. authentication
    let (status, body) = call(&app, "GET", "/v1/me", None, None).await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "no credential is not anonymous access"
    );
    assert_eq!(body["code"], "unauthenticated", "the error body is uniform");

    let (status, _) = call(&app, "GET", "/v1/me", Some("trz_api_9f3a_nonsense"), None).await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "an invented key is refused"
    );

    /* A real prefix with the wrong secret must not authenticate either: the
    prefix is an index, not a credential. */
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
    assert_eq!(body["principal"]["kind"], "key");
    assert_eq!(body["principal"]["scopes"][0], "read");
    assert!(
        body["principal"]["role"].is_null(),
        "a key holds scopes, never a role"
    );

    // -------------------------------------------------------- 2. scopes
    let (status, body) = call(&app, "POST", "/v1/definitions", Some(&reader), Some(DEMO)).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "a read key cannot write");
    assert_eq!(body["code"], "forbidden");
    assert!(
        body["message"]
            .as_str()
            .unwrap_or_default()
            .contains("write"),
        "the error names the scope that was missing: {body}"
    );

    let (status, body) = call(&app, "POST", "/v1/definitions", Some(&writer), Some(DEMO)).await;
    assert_eq!(status, StatusCode::CREATED, "a write key can: {body}");

    // ---------------------------------------------------- 3. revocation
    /* Revoked the way the product revokes it — by writing `revoked_at`, which
    is what the session-plane handler does. What is checked here is that the
    *next request* is refused, not who pressed the button. */
    sqlx::query("UPDATE api_tokens SET revoked_at = now() WHERE name = 'writer'")
        .execute(&owner)
        .await
        .expect("revoke");

    let (status, body) = call(&app, "GET", "/v1/me", Some(&writer), None).await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "a revoked key stops working on the very next request: {body}"
    );

    // -------------------------------------------------- 4. one tenant only
    let (status, body) = call(&app, "GET", "/v1/definitions", Some(&stranger), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body.as_array().map(|a| a.len()),
        Some(0),
        "tenant B sees nothing tenant A pushed"
    );

    let (status, body) = call(&app, "GET", "/v1/definitions", Some(&reader), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_array().map(|a| a.len()), Some(1));

    let (status, body) = call(&app, "GET", "/v1/me", Some(&stranger), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body["org"]["slug"], "auth-b",
        "each key answers for its own org"
    );

    // ------------------------------------------- 5. keys cannot manage keys
    /* Even an `admin` key. The message says the credential is the wrong kind
    rather than the scope being wrong, because "get a better key" is not the
    fix — no key can do this. */
    let root = seed_key(&owner, &org_a, "root", &["admin"]).await;
    for (method, uri) in [("GET", "/v1/tokens"), ("POST", "/v1/tokens")] {
        let (status, body) = call(&app, method, uri, Some(&root), Some("{}")).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{method} {uri}: {body}");
        assert_eq!(body["code"], "wrong_credential", "{body}");
    }

    // ----------------------------------------------------- 6. rate limit
    let tight = router(&app_url, 1);
    let (status, _) = call(&tight, "GET", "/v1/me", Some(&reader), None).await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = call(&tight, "GET", "/v1/me", Some(&reader), None).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(body["code"], "rate_limited");

    /* Health is not behind the limiter, or a saturated tenant would take the
    container's health check down with it. */
    let (status, _) = call(&tight, "GET", "/v1/health", None, None).await;
    assert_eq!(status, StatusCode::OK);

    owner.close().await;
}

fn router(app_url: &str, per_minute: u32) -> Router {
    api::router(AppState {
        metrics: Arc::new(api::observe::Metrics::default()),
        pool: api::db::connect(app_url),
        limits: Arc::new(RateLimiter::per_minute(per_minute)),
        // No throttle in tests: they are one caller by definition.
        sources: Arc::new(RateLimiter::per_minute(1_000_000)),
        payloads: Arc::new(trazium_core::payload::PayloadStore::Fs(
            trazium_core::payload::FsStore::new(std::env::temp_dir().join("trazium-auth-test")),
        )),
        workos: api::workos::Workos::from_env(),
    })
}

/// One request through the real router. Returns the status and the body parsed
/// as JSON (`Value::Null` when the body is not JSON).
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
            .header("content-type", "application/yaml")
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

/// Mints a real key the same way the API does and returns the secret.
async fn seed_key(owner: &PgPool, org: &str, name: &str, scopes: &[&str]) -> String {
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
