//! Projects: what a workflow files under, and who is granted a role in it.
//!
//! Two sentences are being checked, and both are about identity. The slug never
//! follows a rename, because it is in bookmarks, in links somebody filed and in
//! the scope the application remembers between visits — and deleting a project
//! files its workflows nowhere rather than deleting them, because a workflow is
//! not a thing an organisational tidy-up should be able to destroy.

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
use trazium_core::payload::PayloadStore;
use uuid::Uuid;

const TEST_DB: &str = "trazium_projects_test";

#[tokio::test]
async fn a_project_files_workflows_and_never_destroys_them() {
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
        sqlx::query_scalar("INSERT INTO orgs (name, slug) VALUES ('Acme','proj') RETURNING id")
            .fetch_one(&db)
            .await
            .expect("org");
    let ana = member(&db, org, "ana@acme.test", "Ana", "admin").await;
    let ben = member(&db, org, "ben@acme.test", "Ben", "developer").await;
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
    let key = seed_key(&db, org, &["read", "write", "admin"]).await;
    let reader = seed_key(&db, org, &["read"]).await;

    let store = Arc::new(PayloadStore::Fs(trazium_core::payload::FsStore::new(
        std::env::temp_dir().join(format!("trazium-projects-{}", Uuid::new_v4())),
    )));
    let app = router(&api::db::connect(&app_url), store);

    // ------------------------------------------------------------- create
    let (status, body) = call(
        &app,
        "POST",
        "/v1/projects",
        &key,
        Some(&json!({
            "name": "Hiring 2026",
            "description": "Everything the recruiters run",
            "tag": "People",
            "members": [{"memberId": ana, "role": "admin", "title": "Tech lead"},
                        {"memberId": ben, "role": "developer"}]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["slug"], "hiring-2026");
    assert_eq!(body["ownerId"], json!(ana), "the first named, by default");
    assert_eq!(body["members"].as_array().map(Vec::len), Some(2));
    let ana_grant = body["members"]
        .as_array()
        .expect("members")
        .iter()
        .find(|g| g["memberId"] == json!(ana))
        .expect("ana is granted");
    assert_eq!(ana_grant["role"], "admin");
    assert_eq!(
        ana_grant["title"], "Tech lead",
        "the title decides nothing and a reader still needs it"
    );
    assert_eq!(body["workflows"], json!([]), "nothing filed here yet");
    let id = body["id"].as_str().expect("id").to_string();

    let (status, _) = call(
        &app,
        "POST",
        "/v1/projects",
        &key,
        Some(&json!({"name": "hiring 2026"})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "one slug, one project");

    let (status, _) = call(
        &app,
        "POST",
        "/v1/projects",
        &reader,
        Some(&json!({"name": "Anything"})),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "reading a structure and changing it are different powers"
    );

    // -------------------------------------------------- rename, and file
    let (status, body) = call(
        &app,
        "PATCH",
        &format!("/v1/projects/{id}"),
        &key,
        Some(&json!({"name": "Hiring", "workflows": ["screening"]})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["name"], "Hiring");
    assert_eq!(
        body["slug"], "hiring-2026",
        "the slug is identity and does not follow a rename"
    );
    assert_eq!(body["workflows"], json!(["screening"]));

    /* And the scope that reads it agrees, which is the whole point of filing
    anything: the overview and the workflow list narrow to the same set. */
    let (_, scoped) = call(&app, "GET", "/v1/workflows?project=hiring-2026", &key, None).await;
    assert_eq!(
        scoped.as_array().map(Vec::len),
        Some(1),
        "the project's own workflows: {scoped}"
    );
    assert_eq!(scoped[0]["slug"], "screening");

    // A set, not an addition: what is left out stops being filed.
    let (_, body) = call(
        &app,
        "PATCH",
        &format!("/v1/projects/{id}"),
        &key,
        Some(&json!({"workflows": ["billing"]})),
    )
    .await;
    assert_eq!(body["workflows"], json!(["billing"]));

    // ------------------------------------------------------------ grants
    let (status, body) = call(
        &app,
        "PUT",
        &format!("/v1/projects/{id}/members"),
        &key,
        Some(&json!([{"memberId": ben, "role": "developer"}])),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["members"].as_array().map(Vec::len), Some(1));
    assert!(
        body["ownerId"].is_null(),
        "an owner who is no longer a member is not an owner: {body}"
    );

    let (status, body) = call(
        &app,
        "PUT",
        &format!("/v1/projects/{id}/members"),
        &key,
        Some(&json!([{"memberId": Uuid::new_v4(), "role": "developer"}])),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(
        body["message"]
            .as_str()
            .unwrap_or_default()
            .contains("not in this organisation"),
        "a sentence the caller can act on: {body}"
    );

    let (status, body) = call(
        &app,
        "PUT",
        &format!("/v1/projects/{id}/members"),
        &key,
        Some(&json!([{"memberId": ben, "role": "wizard"}])),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");

    /* The refusals left the grants alone: a rejected write that half-applied
    would be worse than one that failed outright. */
    let (_, body) = call(&app, "GET", "/v1/projects", &key, None).await;
    assert_eq!(body[0]["members"].as_array().map(Vec::len), Some(1));

    // ------------------------------------------------------------ delete
    let (status, _) = call(&app, "DELETE", &format!("/v1/projects/{id}"), &key, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, _) = call(&app, "DELETE", &format!("/v1/projects/{id}"), &key, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "gone once");

    let (_, body) = call(&app, "GET", "/v1/workflows", &key, None).await;
    assert_eq!(
        body.as_array().map(Vec::len),
        Some(2),
        "the workflows survive a project's deletion; they stop being filed"
    );

    db.close().await;
}

/// A person, and their membership of this organisation.
async fn member(db: &PgPool, org: Uuid, email: &str, name: &str, role: &str) -> Uuid {
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO users (external_id, email, name) VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(format!("workos_{email}"))
    .bind(email)
    .bind(name)
    .fetch_one(db)
    .await
    .expect("user");

    sqlx::query(
        "INSERT INTO org_members (org_id, user_id, role, status)
         VALUES ($1, $2, $3::org_role, 'active')",
    )
    .bind(org)
    .bind(id)
    .bind(role)
    .execute(db)
    .await
    .expect("membership");
    id
}

fn router(pool: &PgPool, payloads: Arc<PayloadStore>) -> Router {
    api::router(AppState {
        metrics: Arc::new(api::observe::Metrics::default()),
        pool: pool.clone(),
        limits: Arc::new(RateLimiter::per_minute(1_000_000)),
        sources: Arc::new(RateLimiter::per_minute(1_000_000)),
        payloads,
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
