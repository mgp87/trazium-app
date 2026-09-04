//! The public API, version 1.
//!
//! Two rules hold everywhere below:
//!
//!   - every route that touches tenant data takes the [`auth::Auth`] extractor
//!     and queries through [`db::tenant_tx`], so isolation is RLS's job and not
//!     a `WHERE` clause someone has to remember;
//!   - the UI writes through these same endpoints. There is no privileged
//!     internal route, which is why the app can be replaced by `curl` and the
//!     CLI is never a second-class citizen.

pub mod alerts;
pub mod approvals;
pub mod auth;
pub mod cassettes;
pub mod command;
pub mod credentials;
pub mod db;
pub mod definitions;
pub mod error;
pub mod events;
pub mod export;
pub mod guard;
pub mod hooks;
pub mod logs;
pub mod members;
pub mod observe;
pub mod payloads;
pub mod policies;
pub mod projects;
pub mod refs;
pub mod runs;
pub mod tokens;
pub mod usage;
pub mod verify;
pub mod workflows;
pub mod workos;

use axum::{
    Router,
    extract::State,
    http::StatusCode,
    routing::{delete, get, patch, post, put},
};
use sqlx::PgPool;

use crate::auth::AppState;

pub fn router(state: AppState) -> Router {
    routes()
        /* Outermost first: a request is counted before it is parsed, and
        answered with headers whatever happened to it. A limiter behind the
        body extractor would let a stranger spend this process's memory before
        being turned away. */
        .layer(axum::middleware::from_fn(guard::headers))
        /* A span and a Sentry scope per request, so anything reported while it
        is in flight carries the tenant — outside the throttle, because a
        request refused for being too many is still a request worth counting. */
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            observe::context,
        ))
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            guard::throttle,
        ))
        /* Declared rather than left to a default, so the number is somewhere a
        reviewer can find it. A definition is a YAML file somebody wrote and a
        run's input is a webhook body; neither is a megabyte, and the engine
        bounds what a step may carry separately (F-025). */
        .layer(axum::extract::DefaultBodyLimit::max(2 * 1024 * 1024))
        .with_state(state)
}

fn routes() -> Router<AppState> {
    Router::new()
        // Public: the container's HEALTHCHECK and compose's
        // `depends_on: service_healthy` wait on these, before any token exists.
        .route("/v1/health", get(|| async { "ok" }))
        /* Public: the caller is a system somewhere holding a URL, and there is
        no token of ours for it to present. The URL is the credential. */
        .route("/v1/hooks/{token}", post(hooks::receive))
        // Public: a YAML language server fetching the schema carries no token.
        .route("/v1/schema/workflow-v1.json", get(definitions::schema))
        /* Public: a client generator points at a deployment and gets the
        contract that deployment implements. Compiled in rather than read from
        disk, so the binary carries its own contract and a container with no
        working directory still serves it. */
        .route("/v1/openapi.yaml", get(openapi))
        .route("/v1/ready", get(ready))
        // Authenticated.
        .route("/v1/me", get(tokens::me))
        .route("/v1/logs", get(logs::list))
        .route("/v1/org", patch(members::rename))
        .route("/v1/members", get(members::list))
        .route("/v1/org/permissions", get(members::permissions))
        .route(
            "/v1/members/{id}",
            patch(members::set_role).delete(members::remove),
        )
        .route(
            "/v1/definitions",
            get(definitions::list).post(definitions::create),
        )
        .route("/v1/definitions/{hash}", get(definitions::get))
        .route(
            "/v1/credentials",
            get(credentials::list).post(credentials::create),
        )
        .route("/v1/credentials/{name}", delete(credentials::delete))
        .route("/v1/secrets", get(credentials::list_secrets))
        .route(
            "/v1/secrets/{name}",
            put(credentials::put_secret).delete(credentials::delete_secret),
        )
        .route(
            "/v1/alerts/rules",
            get(alerts::list_rules).post(alerts::create_rule),
        )
        .route(
            "/v1/alerts/rules/{id}",
            patch(alerts::update_rule).delete(alerts::delete_rule),
        )
        .route(
            "/v1/alerts/events",
            get(alerts::list_events).delete(alerts::clear_events),
        )
        .route("/v1/alerts/events/ack", post(alerts::acknowledge_all))
        .route("/v1/alerts/events/{id}", delete(alerts::delete_event))
        .route("/v1/alerts/events/{id}/ack", post(alerts::acknowledge))
        .route("/v1/approvals", get(approvals::list))
        /* Optional principal: this is also the endpoint an email link posts
        to, carrying a token signed for one approval instead of a session. */
        .route("/v1/approvals/{run}/{seq}", post(approvals::decide))
        .route("/v1/tokens", get(tokens::list).post(tokens::create))
        .route("/v1/tokens/{id}", delete(tokens::revoke))
        .route(
            "/v1/environments",
            get(refs::environments).post(refs::create_environment),
        )
        .route("/v1/projects", get(projects::list).post(projects::create))
        .route(
            "/v1/projects/{id}",
            patch(projects::update).delete(projects::delete),
        )
        .route("/v1/projects/{id}/members", put(projects::set_members))
        .route(
            "/v1/workflows",
            get(workflows::list).post(workflows::create),
        )
        .route("/v1/workflows/{slug}", get(workflows::get))
        .route(
            "/v1/workflows/{slug}/draft",
            get(workflows::get_draft).put(workflows::put_draft),
        )
        .route("/v1/refs", get(refs::list))
        .route("/v1/workflows/{slug}/refs", get(refs::for_workflow))
        .route("/v1/workflows/{slug}/hooks", get(hooks::list))
        .route("/v1/workflows/{slug}/schedule", get(runs::schedule_of))
        .route("/v1/schedules", get(runs::schedules))
        .route("/v1/schedules/{id}", patch(runs::set_schedule_enabled))
        .route(
            "/v1/workflows/{slug}/hooks/{env}",
            put(hooks::create).delete(hooks::delete),
        )
        .route("/v1/workflows/{slug}/refs/{env}", put(refs::promote))
        .route("/v1/runs", get(runs::list).post(runs::create))
        .route("/v1/runs/{id}/cassette", post(cassettes::create))
        .route("/v1/cassettes", get(cassettes::list))
        .route("/v1/workflows/{slug}/policies", get(policies::for_workflow))
        .route(
            "/v1/workflows/{slug}/policies/violations",
            get(policies::violations),
        )
        .route("/v1/workflows/{slug}/policies/{env}", put(policies::bind))
        .route("/v1/metrics", get(metrics))
        .route("/v1/usage", get(usage::report))
        .route("/v1/overview", get(usage::overview))
        .route("/v1/overview/activity", get(usage::activity))
        .route("/v1/org/limits", get(usage::limits))
        .route("/v1/usage/slots", get(runs::slots))
        .route("/v1/runs/{id}", get(runs::get))
        .route("/v1/runs/{id}/cancel", post(runs::cancel))
        .route("/v1/runs/{id}/pause", post(runs::pause))
        .route("/v1/killswitch", get(command::list).post(command::engage))
        .route("/v1/killswitch/{id}/disarm", post(command::disarm))
        .route(
            "/v1/boundaries",
            get(command::boundaries).post(command::add_boundary),
        )
        .route("/v1/boundaries/{id}", delete(command::remove_boundary))
        .route("/v1/runs/{id}/resume", post(runs::resume))
        .route("/v1/runs/{id}/replay", post(runs::replay))
        .route("/v1/runs/{id}/events", get(events::list))
        .route("/v1/runs/{id}/export", get(export::run))
        .route("/v1/payloads/{hash}", get(payloads::get))
        .route("/v1/runs/{id}/verify", post(verify::run))
}

/// `GET /v1/metrics` — Prometheus text, for whatever scrapes this deployment.
///
/// Behind a credential like everything else. A scrape endpoint left open is a
/// public read of how busy a company is, and "it is only counters" is the
/// argument that ends with somebody's traffic in a competitor's spreadsheet.
/// Prometheus carries a bearer token perfectly well.
async fn metrics(
    State(metrics): State<observe::Shared>,
    auth: auth::Principal,
) -> Result<
    (
        StatusCode,
        [(axum::http::HeaderName, &'static str); 1],
        String,
    ),
    error::ApiError,
> {
    auth.require(auth::Scope::Read)?;
    Ok((
        StatusCode::OK,
        [(
            axum::http::header::CONTENT_TYPE,
            "text/plain; version=0.0.4",
        )],
        metrics.render(),
    ))
}

/// `GET /v1/openapi.yaml` — the contract, for whatever generates a client.
async fn openapi() -> impl axum::response::IntoResponse {
    (
        [(
            axum::http::header::CONTENT_TYPE,
            "application/yaml; charset=utf-8",
        )],
        include_str!("../../../../packages/openapi.yaml"),
    )
}

async fn ready(State(pool): State<PgPool>) -> (StatusCode, &'static str) {
    match sqlx::query("SELECT 1").execute(&pool).await {
        Ok(_) => (StatusCode::OK, "ready"),
        // ponytail: the cache and the payload store join this check when the
        // api holds handles to them. Today Postgres is the only hard
        // dependency of a request.
        Err(_) => (StatusCode::SERVICE_UNAVAILABLE, "database unreachable"),
    }
}
