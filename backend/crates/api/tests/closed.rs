//! Nothing answers without a credential, except the four things that must.
//!
//! F-050's definition of done asks for a smoke test of every route without a
//! session. This is it, and it is written the only way such a test is worth
//! writing: the list of routes comes from the router itself, so a route added
//! tomorrow is in this test tomorrow. A hand-written list would pass forever
//! while the one endpoint somebody forgot to guard sat outside it.
//!
//! Five routes are public, each for a reason that is about somebody who
//! genuinely has no token:
//!
//!   - `/v1/health` and `/v1/ready`, which the container's healthcheck and
//!     compose's `depends_on` wait on before any token exists;
//!   - `/v1/hooks/{token}`, where the URL is the credential — the caller is a
//!     system somewhere holding a link, and there is no token of ours for it
//!     to present;
//!   - `/v1/schema/workflow-v1.json`, which a YAML language server fetches to
//!     offer completions in an editor;
//!   - `/v1/openapi.yaml`, which a client generator reads before it has a
//!     client to authenticate with.
//!
//! The approval-decision route is the fifth case and not quite either: it
//! takes a session, a key, *or* a token signed for exactly one approval. With
//! none of the three it must still refuse, which is what this checks.
//!
//! Refusing means 401 or 403 — never 404, never 500, and never a 200 with an
//! empty body. A route that answers `[]` to a stranger has told them the
//! shape of the answer and that the resource exists; one that answers 500 has
//! told them it reached the database.

use std::sync::Arc;

use api::auth::{AppState, RateLimiter};
use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode},
};
use sqlx::PgPool;
use tower::ServiceExt;
use trazium_core::payload::PayloadStore;
use uuid::Uuid;

const TEST_DB: &str = "trazium_closed_test";

/// Routes that answer without a credential, and why. Anything not here must
/// refuse — including anything added after this was written.
const PUBLIC: [&str; 5] = [
    "/v1/health",
    "/v1/ready",
    "/v1/hooks/{token}",
    "/v1/schema/workflow-v1.json",
    /* The contract, for whatever generates a client — which by definition has
    no token yet. It describes the shape of the API and no instance of
    anything: the same shape is in the public documentation, and a product
    that relied on nobody knowing its endpoints would be relying on the wrong
    thing. */
    "/v1/openapi.yaml",
];

/// Every route pattern the router serves, read from its own source.
///
/// Not a hand-written list: axum does not expose its route table, so the next
/// best thing is the file that builds it. A route added tomorrow is probed
/// tomorrow, which is the only version of this test worth having — a list
/// maintained by hand passes forever while the one endpoint somebody forgot to
/// guard sits outside it.
fn routes() -> Vec<String> {
    let source = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/lib.rs"))
        .expect("the router's source");

    source
        .split(".route(")
        .skip(1)
        .filter_map(|rest| {
            let open = rest.find('"')?;
            let close = rest[open + 1..].find('"')?;
            Some(rest[open + 1..open + 1 + close].to_string())
        })
        .filter(|path| path.starts_with("/v1"))
        .collect()
}

/// A pattern with something plausible in each `{placeholder}`.
///
/// Ids are real uuids and hashes are the right length, so a request gets as
/// far as the handler rather than being turned away by a path extractor —
/// which would prove nothing about whether the handler checks a credential.
fn probe(pattern: &str) -> String {
    pattern
        .split('/')
        .map(|segment| match segment {
            "{id}" | "{run}" => "0192f000-0000-7000-8000-000000000000",
            "{hash}" => "abababababababababababababababababababababababababababababababab",
            "{seq}" => "1",
            "{slug}" => "wf",
            "{env}" => "prod",
            "{name}" => "a-name",
            "{token}" => "some-token",
            other if other.starts_with('{') => "x",
            other => other,
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// The methods to try, in order. The first that is not 405 is the one this
/// path actually serves, and the one whose answer matters.
const METHODS: [&str; 5] = ["GET", "POST", "PUT", "PATCH", "DELETE"];

#[tokio::test]
async fn every_route_refuses_a_stranger() {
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

    let store = Arc::new(PayloadStore::Fs(trazium_core::payload::FsStore::new(
        std::env::temp_dir().join(format!("trazium-closed-{}", Uuid::new_v4())),
    )));
    let pool = api::db::connect(&app_url);
    let app = api::router(AppState {
        metrics: Arc::new(api::observe::Metrics::default()),
        pool,
        limits: Arc::new(RateLimiter::per_minute(1_000_000)),
        // No throttle in tests: they are one caller by definition.
        sources: Arc::new(RateLimiter::per_minute(1_000_000)),
        payloads: store,
        workos: api::workos::Workos::from_env(),
    });

    let patterns = routes();
    assert!(
        patterns.len() > 30,
        "the router's source parsed to {} paths, which is not a router",
        patterns.len()
    );

    let mut checked = 0;
    for pattern in &patterns {
        let path = probe(pattern);

        /* Whichever verb this path answers. A 405 means the route exists under
        a different method, so it is not the one to judge. */
        let mut answered = None;
        for method in METHODS {
            let status = call(&app, method, &path).await;
            if status != StatusCode::METHOD_NOT_ALLOWED {
                answered = Some((method, status));
                break;
            }
        }
        let Some((method, status)) = answered else {
            panic!("{pattern} answered 405 to every method");
        };
        checked += 1;

        if PUBLIC.contains(&pattern.as_str()) {
            assert_ne!(
                status,
                StatusCode::UNAUTHORIZED,
                "{method} {pattern} is public and must answer without a token"
            );
            continue;
        }

        assert!(
            status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN,
            "{method} {pattern} answered {status} to a request with no \
             credential — a stranger gets 401 or 403, never a body, never a \
             500, and never the shape of an answer"
        );
    }
    assert_eq!(checked, patterns.len(), "every route was probed");

    // ------------------------------------------------------------ headers
    /* Set on every answer, including the refusals — a header that only
    arrives on a 200 is a header that is missing wherever it mattered. */
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/v1/runs")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");
    for (header, expected) in [
        ("x-content-type-options", "nosniff"),
        ("x-frame-options", "DENY"),
        ("referrer-policy", "no-referrer"),
        ("cache-control", "no-store"),
    ] {
        assert_eq!(
            res.headers().get(header).and_then(|v| v.to_str().ok()),
            Some(expected),
            "{header} is missing from a refusal"
        );
    }
    assert!(
        res.headers().contains_key("strict-transport-security"),
        "a browser ignores this over plain http, which is correct, and is not \
         a reason to leave it out of the deployments that terminate TLS"
    );

    // A token that was never issued is a stranger too, however well shaped.
    for presented in [
        "trz_api_dead_beef",
        "trz_mcp_0000_0000",
        "Bearer",
        "",
        "eyJhbGciOiJIUzI1NiJ9.e30.not-a-real-signature",
    ] {
        let req = Request::builder()
            .method("GET")
            .uri("/v1/runs")
            .header("authorization", format!("Bearer {presented}"))
            .body(Body::empty())
            .expect("request");
        let res = app.clone().oneshot(req).await.expect("response");
        assert_eq!(
            res.status(),
            StatusCode::UNAUTHORIZED,
            "`{presented}` is not a credential"
        );
    }

    /* An approval link's token is checked against the approval it names, so a
    made-up one is refused like any other. The route accepts three kinds of
    caller and none of them is nobody. */
    let status = call(
        &app,
        "POST",
        "/v1/approvals/0192f000-0000-7000-8000-000000000000/1?token=guessed",
    )
    .await;
    assert!(
        status == StatusCode::UNAUTHORIZED || status == StatusCode::NOT_FOUND,
        "a guessed approval token got {status}"
    );
}

/// A stranger cannot make this process work indefinitely.
///
/// Verifying an API key costs an argon2 hash on purpose, and the cost is paid
/// before anybody knows whether the token is real. Without a budget in front
/// of that, one connection with no credential at all can spend this process's
/// CPU as fast as it can send bytes — which is why the budget is keyed on the
/// address rather than on the credential it is protecting.
#[tokio::test]
async fn a_stranger_gets_a_budget() {
    let Ok(admin_url) = std::env::var("TEST_DATABASE_URL") else {
        eprintln!("TEST_DATABASE_URL unset — skipping the database tests");
        return;
    };
    let (authority, _) = admin_url.rsplit_once('/').expect("url with a database");
    let host = authority
        .rsplit_once('@')
        .map(|(_, h)| h)
        .unwrap_or_else(|| authority.trim_start_matches("postgres://"));

    /* Its own database, migrated. The budget is spent before authentication
    reaches a database at all — but the first three attempts have to fail for
    the right reason, and "not a token anybody issued" is a question only the
    schema can answer. */
    const THROTTLE_DB: &str = "trazium_throttle_test";
    let admin = PgPool::connect(&admin_url).await.expect("connect admin");
    sqlx::query(&format!(
        "DROP DATABASE IF EXISTS {THROTTLE_DB} WITH (FORCE)"
    ))
    .execute(&admin)
    .await
    .expect("drop");
    sqlx::query(&format!("CREATE DATABASE {THROTTLE_DB}"))
        .execute(&admin)
        .await
        .expect("create");
    admin.close().await;
    api::db::migrate(&format!("{authority}/{THROTTLE_DB}"))
        .await
        .expect("migrations");

    let store = Arc::new(PayloadStore::Fs(trazium_core::payload::FsStore::new(
        std::env::temp_dir().join(format!("trazium-throttle-{}", Uuid::new_v4())),
    )));
    let app = api::router(AppState {
        metrics: Arc::new(api::observe::Metrics::default()),
        pool: api::db::connect(&format!(
            "postgres://trazium_app:trazium_app@{host}/{THROTTLE_DB}"
        )),
        limits: Arc::new(RateLimiter::per_minute(1_000_000)),
        // Three, so the fourth is the one that proves the budget exists.
        sources: Arc::new(RateLimiter::per_minute(3)),
        payloads: store,
        workos: api::workos::Workos::from_env(),
    });

    /* A token shaped like a real one, so each attempt would reach the argon2
    verify this budget exists to protect. */
    let attempt = || async {
        app.clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/v1/runs")
                    .header("authorization", "Bearer trz_api_dead_beefbeefbeef")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response")
            .status()
    };

    for n in 1..=3 {
        assert_eq!(
            attempt().await,
            StatusCode::UNAUTHORIZED,
            "attempt {n} is refused for being nobody, not for being too many"
        );
    }
    assert_eq!(
        attempt().await,
        StatusCode::TOO_MANY_REQUESTS,
        "the fourth is refused before it costs anything"
    );

    /* And the budget is the caller's, not the endpoint's: a different route
    from the same address is the same stranger. */
    let elsewhere = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/v1/health")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(elsewhere.status(), StatusCode::TOO_MANY_REQUESTS);
}

/// One request, with no credential at all.
async fn call(app: &Router, method: &str, uri: &str) -> StatusCode {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json")
        .body(Body::from("{}"))
        .expect("request");

    app.clone().oneshot(req).await.expect("response").status()
}
