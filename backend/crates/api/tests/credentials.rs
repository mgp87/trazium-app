//! A customer's provider keys, and what a dump of the database is worth.
//!
//!   1. a key that the provider rejects fails while somebody is looking at the
//!      screen, not three hours later inside a run;
//!   2. a dump contains no usable material — the test greps every table for the
//!      key it just stored;
//!   3. reads never return the value, only the last four characters;
//!   4. rotating a key does not break a run that already resolved the old one.
//!
//! The provider is a real HTTP server on an ephemeral port. Nothing is mocked
//! at the client: what is exercised is the request the api actually sends,
//! including the header each provider wants.

use std::sync::Arc;

use api::auth::{AppState, RateLimiter, mint};
use axum::{
    Router,
    body::Body,
    extract::Request as AxumRequest,
    http::{Request, StatusCode},
    routing::get,
};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use trazium_core::payload::PayloadStore;
use uuid::Uuid;

const TEST_DB: &str = "trazium_credentials_test";
const GOOD_KEY: &str = "sk-ant-api03-a-key-the-provider-likes";
const BAD_KEY: &str = "sk-ant-api03-a-key-the-provider-does-not";

#[tokio::test]
async fn a_key_is_checked_stored_sealed_and_never_returned() {
    let Ok(admin_url) = std::env::var("TEST_DATABASE_URL") else {
        eprintln!("TEST_DATABASE_URL unset — skipping the database tests");
        return;
    };

    // ------------------------------------------------- a provider to talk to
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("addr"));
    tokio::spawn(async move {
        let provider = Router::new().route(
            "/v1/models",
            get(|req: AxumRequest| async move {
                /* The header the api is supposed to send, with the value it is
                supposed to send in it. A stub that accepted anything would
                pass whatever the api did. */
                let presented = req
                    .headers()
                    .get("x-api-key")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or_default()
                    .to_string();
                if presented == GOOD_KEY {
                    (StatusCode::OK, axum::Json(json!({ "data": [] })))
                } else {
                    (
                        StatusCode::UNAUTHORIZED,
                        axum::Json(json!({ "error": "invalid x-api-key" })),
                    )
                }
            }),
        );
        axum::serve(listener, provider).await.ok();
    });

    unsafe {
        std::env::set_var("TRAZIUM_ANTHROPIC_BASE", &base);
        std::env::set_var(
            "TRAZIUM_MASTER_KEY",
            trazium_core::crypto::generate_master_key(),
        );
    }

    // ------------------------------------------------------------ database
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
        sqlx::query_scalar("INSERT INTO orgs (name, slug) VALUES ('Acme','creds') RETURNING id")
            .fetch_one(&owner)
            .await
            .expect("org");
    let root = seed_key(&owner, org, &["read", "admin"]).await;
    let reader = seed_key(&owner, org, &["read"]).await;

    let pool = api::db::connect(&app_url);
    let app = router(&pool);

    // ------------------------------------------- 1. a key that does not work
    let (status, body) = call(
        &app,
        "POST",
        "/v1/credentials",
        &root,
        Some(&json!({
            "name": "anthropic_api_key",
            "provider": "anthropic",
            "env": "prod",
            "value": BAD_KEY,
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "a key the provider rejects is not stored: {body}"
    );
    assert!(
        body["message"]
            .as_str()
            .unwrap_or_default()
            .contains("did not accept"),
        "and the message says who rejected it: {body}"
    );

    let stored: i64 = sqlx::query_scalar("SELECT count(*) FROM secrets")
        .fetch_one(&owner)
        .await
        .expect("count");
    assert_eq!(stored, 0, "nothing was written on the way to failing");

    // --------------------------------------------------- and one that works
    let (status, body) = call(
        &app,
        "POST",
        "/v1/credentials",
        &root,
        Some(&json!({
            "name": "anthropic_api_key",
            "provider": "anthropic",
            "env": "prod",
            "value": GOOD_KEY,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(
        body["hint"], "…ikes",
        "the last four characters, and no more"
    );
    assert!(
        !body.to_string().contains(GOOD_KEY),
        "the response does not echo the value back: {body}"
    );

    // -------------------------------------------------------- 2. the dump
    /* Every text and bytea column of every table, searched for the key. This
    is the DoD's "a dump of the database contains no usable material", asked
    of the database rather than of the design. */
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT c.relname::text FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
          WHERE n.nspname = 'public' AND c.relkind = 'r'",
    )
    .fetch_all(&owner)
    .await
    .expect("tables");

    for table in &tables {
        let found: i64 = sqlx::query_scalar(&format!(
            "SELECT count(*) FROM {table} t WHERE t::text LIKE '%' || $1 || '%'"
        ))
        .bind(GOOD_KEY)
        .fetch_one(&owner)
        .await
        .unwrap_or(0);
        assert_eq!(found, 0, "`{table}` contains the key in the clear");
    }

    // The ciphertext is there, and it is not the key.
    let ciphertext: Vec<u8> = sqlx::query_scalar("SELECT ciphertext FROM secrets LIMIT 1")
        .fetch_one(&owner)
        .await
        .expect("a stored secret");
    assert!(
        ciphertext.len() > 12,
        "nonce and ciphertext, not a placeholder"
    );
    assert!(
        !String::from_utf8_lossy(&ciphertext).contains("sk-ant"),
        "not even a prefix of the key survives"
    );

    /* And the data key that opens it is itself encrypted, so a dump of both
    tables together is still worth nothing without the master key. */
    let wrapped: Vec<u8> = sqlx::query_scalar("SELECT wrapped_data_key FROM tenant_keys")
        .fetch_one(&owner)
        .await
        .expect("a wrapped data key");
    assert!(wrapped.len() > 32);

    // ---------------------------------------------------- 3. reads and scopes
    let (status, body) = call(&app, "GET", "/v1/credentials", &reader, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body[0]["provider"], "anthropic");
    assert_eq!(body[0]["hint"], "…ikes");
    assert!(
        !body.to_string().contains(GOOD_KEY),
        "a list is metadata: {body}"
    );
    assert!(
        body[0].get("value").is_none() && body[0].get("ciphertext").is_none(),
        "and has no field a value could hide in: {body}"
    );

    let (status, _) = call(
        &app,
        "POST",
        "/v1/credentials",
        &reader,
        Some(&json!({
            "name": "sneaky", "provider": "anthropic", "env": "prod", "value": GOOD_KEY
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "read cannot set a credential"
    );

    // ------------------------------------------------------- 4. rotation
    /* A run resolves its credential at the step that needs it. This is that
    read, and it happens before the rotation — as an in-flight run's would. */
    let mut tx = api::db::tenant_tx(&pool, &org.to_string())
        .await
        .expect("tenant tx");
    let in_flight = trazium_runtime::secrets::resolve(&mut tx, org, "anthropic_api_key", "prod")
        .await
        .expect("resolve")
        .expect("a value");
    tx.commit().await.expect("commit");
    assert_eq!(in_flight, GOOD_KEY);

    let rotated = format!("{GOOD_KEY}-rotated");
    let (status, body) = call(
        &app,
        "POST",
        "/v1/credentials",
        &root,
        Some(&json!({
            "name": "anthropic_api_key",
            "provider": "anthropic",
            "env": "prod",
            "value": rotated,
            // The stub only likes the original; skipping the check is what an
            // air-gapped install does, and it keeps this test about rotation.
            "skipValidation": true,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");

    assert_eq!(
        in_flight, GOOD_KEY,
        "a run that already resolved keeps the value it resolved"
    );

    let mut tx = api::db::tenant_tx(&pool, &org.to_string())
        .await
        .expect("tenant tx");
    let after = trazium_runtime::secrets::resolve(&mut tx, org, "anthropic_api_key", "prod")
        .await
        .expect("resolve")
        .expect("a value");
    tx.commit().await.expect("commit");
    assert_eq!(after, rotated, "and a run that starts now gets the new one");

    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM secrets")
        .fetch_one(&owner)
        .await
        .expect("count");
    assert_eq!(count, 1, "rotation replaces rather than accumulates");

    // ------------------------------------------------------------- delete
    let (status, _) = call(
        &app,
        "DELETE",
        "/v1/credentials/anthropic_api_key",
        &reader,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, _) = call(
        &app,
        "DELETE",
        "/v1/credentials/anthropic_api_key",
        &root,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, _) = call(&app, "DELETE", "/v1/credentials/never-existed", &root, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    owner.close().await;
}

fn router(pool: &PgPool) -> Router {
    api::router(AppState {
        metrics: Arc::new(api::observe::Metrics::default()),
        pool: pool.clone(),
        limits: Arc::new(RateLimiter::per_minute(1_000_000)),
        // No throttle in tests: they are one caller by definition.
        sources: Arc::new(RateLimiter::per_minute(1_000_000)),
        payloads: Arc::new(PayloadStore::Fs(trazium_core::payload::FsStore::new(
            std::env::temp_dir().join("trazium-credentials-test"),
        ))),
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
