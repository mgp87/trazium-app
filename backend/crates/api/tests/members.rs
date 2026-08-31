//! Who is in an organisation, and what they may do about each other.
//!
//! This is the half that needs a database: the list, the writes, the refusals
//! a caller can actually provoke, and the events they leave behind. The two
//! rules themselves — an organisation always has an owner, and only an owner
//! grants ownership — are a pure function with its own exhaustive tests
//! (`members::may_change`), because a rule that can only be exercised by
//! minting a signed session is a rule nobody checks every case of.
//!
//! What is checked here:
//!
//!   1. the list is readable by everybody in the organisation, because a list
//!      only an owner can open is a list nobody checks;
//!   2. an ordinary role change works, and lands in the chain;
//!   3. an API key holds `admin` without being anybody, so it cannot touch
//!      ownership in either direction — ownership is a person;
//!   4. a membership ends without ending the person, because every event they
//!      wrote names them;
//!   5. the organisation's chain still verifies with all of it in.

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

const TEST_DB: &str = "trazium_members_test";

#[tokio::test]
async fn an_organisation_always_has_an_owner() {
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
        sqlx::query_scalar("INSERT INTO orgs (name, slug) VALUES ('Acme','members') RETURNING id")
            .fetch_one(&db)
            .await
            .expect("org");

    /* Four people, one of each role — the shape of a real organisation rather
    than the two-row minimum the rules could be checked against. */
    let owner = member(&db, org, "ada@acme.test", "Ada", "owner").await;
    let _admin = member(&db, org, "dele@acme.test", "Dele", "admin").await;
    let dev = member(&db, org, "grace@acme.test", "Grace", "developer").await;
    let auditor = member(&db, org, "rui@acme.test", "Rui", "auditor").await;

    let store = Arc::new(PayloadStore::Fs(trazium_core::payload::FsStore::new(
        std::env::temp_dir().join(format!("trazium-members-{}", Uuid::new_v4())),
    )));
    let pool = api::db::connect(&app_url);
    let app = router(&pool, store);

    let key = seed_key(&db, org, &["read", "write", "admin"]).await;

    // ------------------------------------------------------ 1. the list
    let (status, body) = call(&app, "GET", "/v1/members", &key, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let rows = body.as_array().expect("a list");
    assert_eq!(rows.len(), 4, "{body}");
    let roles: Vec<&str> = rows.iter().filter_map(|r| r["role"].as_str()).collect();
    assert_eq!(roles, vec!["owner", "admin", "developer", "auditor"]);
    assert!(
        rows.iter().all(|r| r["email"].is_string()),
        "a member is a person, so the list says who: {body}"
    );

    /* A read-only key sees the list. Who your colleagues are and what they may
    do is not a secret from them. */
    let reader = seed_key(&db, org, &["read"]).await;
    let (status, _) = call(&app, "GET", "/v1/members", &reader, None).await;
    assert_eq!(status, StatusCode::OK);

    // ------------------------------------------- 2. an ordinary role change
    let (status, body) = call(
        &app,
        "PATCH",
        &format!("/v1/members/{dev}"),
        &key,
        Some(&json!({ "role": "auditor" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["role"], "auditor");

    // ------------------------------- 3. a key is admin, and is not anybody
    for (target, role, what) in [
        (owner, "admin", "take ownership away"),
        (dev, "owner", "hand ownership out"),
    ] {
        let (status, body) = call(
            &app,
            "PATCH",
            &format!("/v1/members/{target}"),
            &key,
            Some(&json!({ "role": role })),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::FORBIDDEN,
            "a key must not {what}: {body}"
        );
        assert_eq!(body["code"], "not_owner", "{body}");
    }

    // Nor remove an owner, for the same reason.
    let (status, body) = call(&app, "DELETE", &format!("/v1/members/{owner}"), &key, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["code"], "not_owner");

    /* And the ordinary changes it may make do not touch ownership, so the
    organisation still has exactly the one owner it started with. */
    let owners: i64 = sqlx::query_scalar("SELECT count(*) FROM org_members WHERE role = 'owner'")
        .fetch_one(&db)
        .await
        .expect("count");
    assert_eq!(owners, 1);

    // ------------------------------------------------------- 5. and removal
    let (status, body) = call(
        &app,
        "DELETE",
        &format!("/v1/members/{auditor}"),
        &key,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (_, body) = call(&app, "GET", "/v1/members", &key, None).await;
    assert_eq!(body.as_array().map(Vec::len), Some(3), "{body}");
    /* The person's own row stays: every event they ever wrote names them, and
    a log that says "deleted user" where an actor used to be has lost the
    answer it existed to keep. */
    let still_there: i64 = sqlx::query_scalar("SELECT count(*) FROM users WHERE id = $1")
        .bind(auditor)
        .fetch_one(&db)
        .await
        .expect("count");
    assert_eq!(still_there, 1);

    // ------------------------------------------------------ what it refuses
    let (status, _) = call(
        &app,
        "PATCH",
        &format!("/v1/members/{dev}"),
        &reader,
        Some(&json!({ "role": "admin" })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "reading is not administering"
    );

    let (status, body) = call(
        &app,
        "PATCH",
        &format!("/v1/members/{dev}"),
        &key,
        Some(&json!({ "role": "sysadmin" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");

    // Somebody else's member, and somebody who does not exist: the same answer.
    let (status, _) = call(
        &app,
        "PATCH",
        &format!("/v1/members/{}", Uuid::new_v4()),
        &key,
        Some(&json!({ "role": "admin" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // --------------------------------------------- 6. naming the organisation
    /* An organisation's first name is the WorkOS id it was created under,
    because that is all anybody knew at the time. This is where somebody says
    what it is actually called. */
    let (status, body) = call(
        &app,
        "PATCH",
        "/v1/org",
        &key,
        Some(&json!({ "name": "Acme Logistics" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["name"], "Acme Logistics");

    let (_, me) = call(&app, "GET", "/v1/me", &key, None).await;
    assert_eq!(me["org"]["name"], "Acme Logistics");
    assert_eq!(
        me["org"]["slug"], "members",
        "the slug stays: it is in bookmarked URLs and in issued tokens, and a \
         rename is not a reason to break either"
    );

    let (status, body) = call(
        &app,
        "PATCH",
        "/v1/org",
        &key,
        Some(&json!({ "name": "  " })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");

    let (status, _) = call(
        &app,
        "PATCH",
        "/v1/org",
        &reader,
        Some(&json!({ "name": "Whoever" })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "reading is not administering"
    );

    // ------------------------------------------------- 7. it is all recorded
    let control = api::refs::control_run(org).to_string();
    let (_, events) = call(
        &app,
        "GET",
        &format!("/v1/runs/{control}/events?limit=500"),
        &key,
        None,
    )
    .await;
    let types: Vec<&str> = events["events"]
        .as_array()
        .expect("a chain")
        .iter()
        .filter_map(|e| e["type"].as_str())
        .collect();
    assert_eq!(
        types
            .iter()
            .filter(|t| **t == "member.role_changed")
            .count(),
        1,
        "one per change, and nothing for the refusals: {types:?}"
    );
    assert_eq!(types.iter().filter(|t| **t == "member.removed").count(), 1);
    assert_eq!(
        types.iter().filter(|t| **t == "org.renamed").count(),
        1,
        "and the rename with them — one refused, one no-op, one change"
    );

    let changed = events["events"]
        .as_array()
        .expect("a chain")
        .iter()
        .find(|e| e["type"] == "member.role_changed")
        .expect("the first change");
    assert_eq!(changed["payload"]["from"], "developer");
    assert_eq!(changed["payload"]["to"], "auditor");
    assert!(
        !changed["actor"].as_str().unwrap_or_default().is_empty(),
        "a grant of authority names who made it: {changed}"
    );

    // The chain these landed in still adds up.
    let (status, report) = call(
        &app,
        "POST",
        &format!("/v1/runs/{control}/verify"),
        &key,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{report}");
    assert_eq!(report["exitCode"], 0, "{report}");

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
        // No throttle in tests: they are one caller by definition.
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
        Some(json) => req
            .header("content-type", "application/json")
            .body(Body::from(json.to_string())),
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
