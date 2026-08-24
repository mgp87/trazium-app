//! The API process.
//!
//! Migrations run here only when an owner URL is handed in: the serving pool
//! connects as `trazium_app`, which by design cannot CREATE anything and holds
//! no UPDATE or DELETE on the event chain.

use std::{net::SocketAddr, sync::Arc};

use api::{
    auth::{AppState, RateLimiter},
    db,
};

/// Generous by default: the limit exists to cap a runaway script, and a real
/// pipeline pushing definitions in CI should never notice it.
const DEFAULT_RATE_LIMIT: u32 = 600;

#[tokio::main]
async fn main() {
    let listen = std::env::var("TRAZIUM_LISTEN").unwrap_or_else(|_| "0.0.0.0:8080".into());
    let addr: SocketAddr = listen.parse().expect("TRAZIUM_LISTEN must be host:port");

    if let Ok(owner_url) = std::env::var("MIGRATE_DATABASE_URL") {
        db::migrate(&owner_url).await.expect("migrations");
        println!("migrations applied");
    }

    let per_minute = std::env::var("TRAZIUM_RATE_LIMIT_PER_MINUTE")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(DEFAULT_RATE_LIMIT);

    let state = AppState {
        pool: db::connect(&std::env::var("DATABASE_URL").expect("DATABASE_URL")),
        limits: Arc::new(RateLimiter::per_minute(per_minute)),
        payloads: Arc::new(api::payloads::from_env()),
        workos: api::workos::Workos::from_env(),
    };

    /* Runs that were executing when this process (or its predecessor) stopped.
    Each continues from the first step that never completed — the difference
    between "we lost your run" and a pause nobody noticed. */
    match trazium_runtime::engine::resume_orphans(&state.pool, &state.payloads).await {
        Ok(0) => {}
        Ok(n) => println!("resumed {n} interrupted run(s)"),
        Err(e) => eprintln!("could not resume interrupted runs: {e}"),
    }

    let listener = tokio::net::TcpListener::bind(addr).await.expect("bind");
    println!("trazium-api listening on {addr}");
    axum::serve(listener, api::router(state))
        .await
        .expect("serve");
}
