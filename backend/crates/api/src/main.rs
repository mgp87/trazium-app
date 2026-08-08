//! The API process.
//!
//! Two routes so far:
//!   /v1/health  liveness — the container's HEALTHCHECK and compose's
//!               `depends_on: service_healthy` both wait on this one, so it
//!               must answer before the database does.
//!   /v1/ready   readiness — Postgres actually reachable.
//!
//! Migrations run here only when an owner URL is handed in: the serving pool
//! connects as `trazium_app`, which by design cannot CREATE anything.

use std::net::SocketAddr;

use api::db;
use axum::{Router, extract::State, http::StatusCode, routing::get};
use sqlx::PgPool;

#[tokio::main]
async fn main() {
    let listen = std::env::var("TRAZIUM_LISTEN").unwrap_or_else(|_| "0.0.0.0:8080".into());
    let addr: SocketAddr = listen.parse().expect("TRAZIUM_LISTEN must be host:port");

    if let Ok(owner_url) = std::env::var("MIGRATE_DATABASE_URL") {
        db::migrate(&owner_url).await.expect("migrations");
        println!("migrations applied");
    }

    let pool = db::connect(&std::env::var("DATABASE_URL").expect("DATABASE_URL"));

    let app = Router::new()
        .route("/v1/health", get(|| async { "ok" }))
        .route("/v1/ready", get(ready))
        .with_state(pool);

    let listener = tokio::net::TcpListener::bind(addr).await.expect("bind");
    println!("trazium-api listening on {addr}");
    axum::serve(listener, app).await.expect("serve");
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
