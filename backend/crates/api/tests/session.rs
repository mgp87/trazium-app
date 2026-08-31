//! The session plane, and the wall between it and the key plane.
//!
//! A real RS256 token, verified against a real JWKS served over a real socket —
//! the only thing standing in for WorkOS is the key pair, generated here so no
//! private key is checked into this repository. Everything downstream of
//! `verify` is the production path: the same claims, the same provisioning
//! function, the same extractors.
//!
//! What it pins:
//!   1. a verified session provisions the organisation, the user and the
//!      membership on first sight, and the first person through is its owner;
//!   2. an API key cannot reach key management at all — not with `admin`, not
//!      with anything;
//!   3. a session cannot be forged, replayed after expiry, or signed by a key
//!      WorkOS does not publish;
//!   4. the two planes never fall back to one another.

use std::sync::Arc;

use api::auth::{AppState, RateLimiter, mint};
use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode},
    routing::get,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use jsonwebtoken::{Algorithm, EncodingKey, Header};
use rsa::{RsaPrivateKey, pkcs1::EncodeRsaPrivateKey, traits::PublicKeyParts};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

const TEST_DB: &str = "trazium_session_test";
const KID: &str = "test-key-1";

#[tokio::test]
async fn a_person_signs_in_and_a_key_never_becomes_one() {
    let Ok(admin_url) = std::env::var("TEST_DATABASE_URL") else {
        eprintln!("TEST_DATABASE_URL unset — skipping the database tests");
        return;
    };

    // ------------------------------------------------- a stand-in for WorkOS
    /* 2048 bits because that is what WorkOS publishes; the generation is the
    slowest thing in this test and still under a second. */
    let mut rng = rand::thread_rng();
    let private = RsaPrivateKey::new(&mut rng, 2048).expect("a key pair");
    let public = private.to_public_key();

    let jwks = json!({
        "keys": [{
            "kty": "RSA",
            "use": "sig",
            "alg": "RS256",
            "kid": KID,
            "n": URL_SAFE_NO_PAD.encode(public.n().to_bytes_be()),
            "e": URL_SAFE_NO_PAD.encode(public.e().to_bytes_be()),
        }]
    });

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let jwks_url = format!("http://{}/jwks", listener.local_addr().expect("addr"));
    tokio::spawn(async move {
        let served = jwks.clone();
        let app = Router::new().route(
            "/jwks",
            get(move || {
                let served = served.clone();
                async move { axum::Json(served) }
            }),
        );
        axum::serve(listener, app).await.ok();
    });

    let pem = private
        .to_pkcs1_pem(rsa::pkcs1::LineEnding::LF)
        .expect("pem");
    let signing = EncodingKey::from_rsa_pem(pem.as_bytes()).expect("signing key");

    /* This process is the api; setting its environment is how a deployment
    configures WorkOS. Both halves, because keys without a client id is the
    configuration the api refuses to start under (F-072): the issuer is pinned
    from the client id, and unpinned keys accept anything they ever signed. */
    unsafe {
        std::env::set_var("WORKOS_JWKS_URL", &jwks_url);
        std::env::set_var("WORKOS_CLIENT_ID", CLIENT_ID);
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

    let app = api::router(AppState {
        metrics: Arc::new(api::observe::Metrics::default()),
        pool: api::db::connect(&app_url),
        limits: Arc::new(RateLimiter::per_minute(10_000)),
        // No throttle in tests: they are one caller by definition.
        sources: Arc::new(RateLimiter::per_minute(1_000_000)),
        payloads: Arc::new(trazium_core::payload::PayloadStore::Fs(
            trazium_core::payload::FsStore::new(std::env::temp_dir().join("trazium-session-test")),
        )),
        workos: api::workos::Workos::from_env(),
    });

    // -------------------------------------- 1. the first person through
    let ada = sign(&signing, "user_ada", Some("org_acme"), None, 3600);
    let (status, body) = call(&app, "GET", "/v1/me", Some(&ada), None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["principal"]["kind"], "user");
    assert_eq!(
        body["principal"]["role"], "owner",
        "the first member of a new organisation owns it, or nobody can grant anything"
    );
    let org_slug = body["org"]["slug"].as_str().expect("a slug").to_string();

    /* Provisioned from nothing: the organisation, the user, the membership —
    and the environments, because the trigger from 0009 fires on the org
    insert like it would for any other. */
    let owner = PgPool::connect(&owner_url).await.expect("connect owner");
    let envs: Vec<String> = sqlx::query_scalar(
        "SELECT e.slug FROM environments e JOIN orgs o ON o.id = e.org_id
         WHERE o.external_id = 'org_acme' ORDER BY e.rank",
    )
    .fetch_all(&owner)
    .await
    .expect("environments");
    assert_eq!(
        envs,
        vec!["draft", "prod"],
        "a usable organisation from day one"
    );

    // Signing in again is the same organisation, not a second one.
    let (_, body) = call(&app, "GET", "/v1/me", Some(&ada), None).await;
    assert_eq!(body["org"]["slug"], org_slug);

    // ------------------------------------- 2. a person may manage keys
    let (status, body) = call(
        &app,
        "POST",
        "/v1/tokens",
        Some(&ada),
        Some(&json!({ "name": "ci", "scopes": ["read", "write", "deploy"] }).to_string()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let key = body["secret"]
        .as_str()
        .expect("the secret, once")
        .to_string();
    let key_id = body["token"]["id"].as_str().expect("id").to_string();

    // ---------------------------- 3. and the key it made cannot make another
    let (status, body) = call(&app, "GET", "/v1/me", Some(&key), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["principal"]["kind"], "key", "a key is never a person");
    assert!(body["principal"]["role"].is_null());

    for (method, uri, payload) in [
        ("GET", "/v1/tokens", None),
        (
            "POST",
            "/v1/tokens",
            Some(json!({ "name": "another", "scopes": ["admin"] })),
        ),
        ("DELETE", &format!("/v1/tokens/{key_id}") as &str, None),
    ] {
        let (status, body) = call(
            &app,
            method,
            uri,
            Some(&key),
            payload.as_ref().map(|p| p.to_string()).as_deref(),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::FORBIDDEN,
            "{method} {uri} must be closed to keys: {body}"
        );
        assert_eq!(
            body["code"], "wrong_credential",
            "and must say it is the wrong kind of credential, not the wrong scope: {body}"
        );
    }

    /* The same key works perfectly on the data plane — this is a wall between
    planes, not a broken key. */
    let (status, _) = call(&app, "GET", "/v1/definitions", Some(&key), None).await;
    assert_eq!(status, StatusCode::OK);

    // ------------------------------ 4. a second person is not an owner
    let grace = sign(&signing, "user_grace", Some("org_acme"), None, 3600);
    let (status, body) = call(&app, "GET", "/v1/me", Some(&grace), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body["principal"]["role"], "developer",
        "joining an organisation does not make you its owner"
    );

    let (status, body) = call(
        &app,
        "POST",
        "/v1/tokens",
        Some(&grace),
        Some(&json!({ "name": "mine", "scopes": ["read"] }).to_string()),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "minting a key is not a developer's action"
    );
    assert_eq!(body["code"], "forbidden", "{body}");

    // A developer can still do a developer's job.
    let (status, _) = call(
        &app,
        "POST",
        "/v1/definitions",
        Some(&grace),
        Some("version: 1\nname: demo\nnodes:\n  - id: a\n    type: trigger.manual\n"),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    // ------------------------------------------- 5. forgeries and staleness
    // Well past the 30 seconds of clock skew the verifier tolerates.
    let expired = sign(&signing, "user_ada", Some("org_acme"), None, -600);
    let (status, _) = call(&app, "GET", "/v1/me", Some(&expired), None).await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "an expired session is over"
    );

    let mut elsewhere = rand::thread_rng();
    let other = RsaPrivateKey::new(&mut elsewhere, 2048).expect("another key");
    let other_pem = other.to_pkcs1_pem(rsa::pkcs1::LineEnding::LF).expect("pem");
    let forged = sign(
        &EncodingKey::from_rsa_pem(other_pem.as_bytes()).expect("key"),
        "user_ada",
        Some("org_acme"),
        None,
        3600,
    );
    let (status, _) = call(&app, "GET", "/v1/me", Some(&forged), None).await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "a token WorkOS did not sign is not a session"
    );

    /* Signed by the right key, for the wrong application. WorkOS signs for
    every client it serves, so without the issuer pinned this token — real
    signature, real keys, someone else's tenant entirely — would be accepted
    as a session here. That is the configuration `Workos::from_env` refuses to
    start under, and this is what it is protecting. */
    let now = chrono::Utc::now().timestamp();
    let mut header = Header::new(Algorithm::RS256);
    header.kid = Some(KID.into());
    let neighbour = jsonwebtoken::encode(
        &header,
        &json!({
            "sub": "user_ada",
            "sid": "session_test",
            "org_id": "org_acme",
            "iss": "https://api.workos.com/user_management/client_01SOMEONE_ELSE",
            "iat": now - 10,
            "exp": now + 3600,
        }),
        &signing,
    )
    .expect("sign");
    let (status, _) = call(&app, "GET", "/v1/me", Some(&neighbour), None).await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "a token these keys signed for another application is not a session here"
    );

    // A session that names no organisation has no tenant to act in.
    let unscoped = sign(&signing, "user_ada", None, None, 3600);
    let (status, body) = call(&app, "GET", "/v1/me", Some(&unscoped), None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "no_organisation");

    // ------------------------------------------- 6. the planes never blur
    /* A `trz_` string is refused as a key and never retried as a session, so a
    revoked key does not become an anonymous session or anything else. */
    let (status, _) = call(&app, "GET", "/v1/me", Some("trz_api_dead_beefbeef"), None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // And a JWT is never tried as a key: this one is well-formed and unknown.
    let stranger = sign(&signing, "user_nobody", Some("org_other"), None, 3600);
    let (status, body) = call(&app, "GET", "/v1/definitions", Some(&stranger), None).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "a new organisation is provisioned, and sees its own nothing: {body}"
    );
    assert_eq!(body.as_array().map(|a| a.len()), Some(0));

    owner.close().await;
}

/// The client this deployment is configured for. Its tokens name it as their
/// issuer, and tokens naming anything else are refused — which is the point of
/// pinning it.
const CLIENT_ID: &str = "client_01TEST";

/// A token shaped like the ones AuthKit issues.
fn sign(
    key: &EncodingKey,
    sub: &str,
    org: Option<&str>,
    role: Option<&str>,
    lifetime_secs: i64,
) -> String {
    let now = chrono::Utc::now().timestamp();
    let mut claims = json!({
        "sub": sub,
        "sid": "session_test",
        "iss": format!("https://api.workos.com/user_management/{CLIENT_ID}"),
        "iat": now - 10,
        "exp": now + lifetime_secs,
    });
    if let Some(org) = org {
        claims["org_id"] = json!(org);
    }
    if let Some(role) = role {
        claims["role"] = json!(role);
    }

    let mut header = Header::new(Algorithm::RS256);
    header.kid = Some(KID.into());
    jsonwebtoken::encode(&header, &claims, key).expect("sign")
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

/// Unused here, but the key plane's own tests live next door and share the
/// helper's shape; keeping it makes the two files readable side by side.
#[allow(dead_code)]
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
