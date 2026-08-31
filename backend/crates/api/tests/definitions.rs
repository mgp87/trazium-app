//! Pushing versions through `/v1`, against a real Postgres.
//!
//! The promise being checked is the one a customer feels: the same definition
//! is the same version no matter which door it came through or how the file was
//! formatted, and a file that will not parse comes back saying where.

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
use uuid::Uuid;

const TEST_DB: &str = "trazium_definitions_test";

const DEMO: &str = r#"
version: 1
name: demo
nodes:
  - id: inbound
    type: trigger.webhook
    position: { x: 0, y: 0 }
    config:
      path: /hooks/demo
  - id: notify
    type: connection.slack
    position: { x: 240, y: 0 }
edges:
  - { from: inbound, to: notify }
"#;

/// The same definition, written by someone else: keys reordered, nodes in the
/// other order, quotes where the first had none, a comment at the end.
const RESTYLED: &str = r#"
name: "demo"
version: 1
edges:
  - from: inbound
    to: notify
nodes:
  - id: notify
    type: connection.slack
    position:
      y: 0
      x: 240
  - id: inbound
    type: trigger.webhook
    config: { path: "/hooks/demo" }
    position: { x: 0, y: 0 }   # where it sits on the canvas
"#;

#[tokio::test]
async fn one_definition_is_one_version_however_it_arrives() {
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
    let org_a: Uuid =
        sqlx::query_scalar("INSERT INTO orgs (name, slug) VALUES ('A','def-a') RETURNING id")
            .fetch_one(&owner)
            .await
            .expect("org a");
    let org_b: Uuid =
        sqlx::query_scalar("INSERT INTO orgs (name, slug) VALUES ('B','def-b') RETURNING id")
            .fetch_one(&owner)
            .await
            .expect("org b");
    let writer = seed_token(&owner, org_a, &["write", "read"]).await;
    let reader = seed_token(&owner, org_a, &["read"]).await;
    let stranger = seed_token(&owner, org_b, &["read", "write"]).await;
    owner.close().await;

    let app = router(&app_url);

    // ------------------------------------------------------ the first push
    let (status, body) = call(&app, "POST", "/v1/definitions", Some(&writer), Some(DEMO)).await;
    assert_eq!(status, StatusCode::CREATED, "a new definition: {body}");
    let hash = body["defHash"].as_str().expect("a hash").to_string();
    assert_eq!(hash.len(), 64);
    assert_eq!(body["name"], "demo");
    assert_eq!(body["kind"], "workflow");
    assert!(
        body["createdBy"]
            .as_str()
            .unwrap_or_default()
            .starts_with("token:"),
        "the record names who pushed it: {body}"
    );

    // ---------------------------------------- formatting is not a version
    let (status, body) = call(
        &app,
        "POST",
        "/v1/definitions",
        Some(&writer),
        Some(RESTYLED),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "the same content again is not a new version"
    );
    assert_eq!(body["defHash"], hash, "two spellings, one definition");

    /* The editor pushes canonical JSON rather than YAML. Same door, same
    parser, same hash — this is the DoD's "from the UI and from curl". */
    let canonical = body["content"].clone();
    let (status, body) = call(
        &app,
        "POST",
        "/v1/definitions",
        Some(&writer),
        Some(&canonical.to_string()),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body["defHash"], hash,
        "JSON is YAML, and lands in the same row"
    );

    // -------------------------------------------------------------- reads
    let (status, body) = call(
        &app,
        "GET",
        &format!("/v1/definitions/{hash}"),
        Some(&reader),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["content"]["nodes"][0]["id"], "inbound", "sorted by id");
    assert_eq!(body["content"]["nodes"][0]["type"], "trigger.webhook");
    assert_eq!(
        body["content"]["nodes"][0]["position"]["x"], 0,
        "the file shape, not the canvas shape"
    );

    let (status, body) = call(&app, "GET", "/v1/definitions", Some(&reader), None).await;
    assert_eq!(status, StatusCode::OK);
    let listed = body.as_array().expect("a list");
    assert_eq!(listed.len(), 1, "one push, one version");
    assert_eq!(listed[0]["defHash"], hash);
    assert!(
        listed[0].get("content").is_none(),
        "a version list is not a pile of workflow bodies"
    );

    // ------------------------------------------------------------- scopes
    let (status, _) = call(&app, "POST", "/v1/definitions", Some(&reader), Some(DEMO)).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "read cannot push");
    let (status, _) = call(&app, "POST", "/v1/definitions", None, Some(DEMO)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // ------------------------------------------------------- one tenant only
    let (status, _) = call(
        &app,
        "GET",
        &format!("/v1/definitions/{hash}"),
        Some(&stranger),
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "not another tenant's version"
    );

    // Tenant B pushing the identical file gets its own row with the same hash:
    // content addressing is global, ownership is not.
    let (status, body) = call(&app, "POST", "/v1/definitions", Some(&stranger), Some(DEMO)).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(body["defHash"], hash);

    // ------------------------------------------------------- bad input
    let (status, body) = call(
        &app,
        "POST",
        "/v1/definitions",
        Some(&writer),
        Some("version: 1\nname: x\nnodes: [oops\n"),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "bad_request");
    assert!(
        body["message"]
            .as_str()
            .unwrap_or_default()
            .contains("line"),
        "a file that will not parse says where: {body}"
    );

    for (source, expected) in [
        (
            DEMO.replace("trigger.webhook", "connection.http"),
            "trigger",
        ),
        (DEMO.replace("to: notify", "to: nowhere"), "not a node"),
        (
            DEMO.replace("type: connection.slack", "type: made.up"),
            "unknown type",
        ),
    ] {
        let (status, body) = call(
            &app,
            "POST",
            "/v1/definitions",
            Some(&writer),
            Some(&source),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert!(
            body["message"]
                .as_str()
                .unwrap_or_default()
                .contains(expected),
            "expected an error about `{expected}`: {body}"
        );
    }

    let (status, _) = call(&app, "POST", "/v1/definitions", Some(&writer), Some("   ")).await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "an empty body is not a version"
    );

    // ------------------------------------------------------------ the schema
    /* Public on purpose: the YAML language server in a customer's editor
    fetches this with no token, and it is the same schema this build
    validates against. */
    let (status, body) = call(&app, "GET", "/v1/schema/workflow-v1.json", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["$id"], "https://trazium.dev/schema/workflow-v1.json");
    let kinds = body["$defs"]["Node"]["properties"]["type"]["enum"]
        .as_array()
        .expect("the node type enum");
    assert!(kinds.iter().any(|k| k == "trigger.webhook"));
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
            trazium_core::payload::FsStore::new(std::env::temp_dir().join("trazium-def-test")),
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
            .header("content-type", "application/yaml")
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
