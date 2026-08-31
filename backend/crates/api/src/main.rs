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
    /* Before anything else, so a failure during startup is reported rather
    than printed into a container log nobody is watching. The guard lives for
    the whole of `main`: dropping it stops Sentry's sender mid-flush. */
    let _sentry = api::observe::init();

    let listen = std::env::var("TRAZIUM_LISTEN").unwrap_or_else(|_| "0.0.0.0:8080".into());
    let addr: SocketAddr = listen.parse().expect("TRAZIUM_LISTEN must be host:port");

    if let Ok(owner_url) = std::env::var("MIGRATE_DATABASE_URL") {
        db::migrate(&owner_url).await.expect("migrations");
        tracing::info!("migrations applied");
    }

    let per_minute = std::env::var("TRAZIUM_RATE_LIMIT_PER_MINUTE")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(DEFAULT_RATE_LIMIT);

    let state = AppState {
        pool: db::connect(&std::env::var("DATABASE_URL").expect("DATABASE_URL")),
        limits: Arc::new(RateLimiter::per_minute(per_minute)),
        /* Per address, before a credential is known — the budget that stops a
        stranger spending this process's CPU on argon2. Generous by design:
        see `guard::PER_SOURCE_PER_MINUTE`. */
        sources: Arc::new(RateLimiter::per_minute(api::guard::PER_SOURCE_PER_MINUTE)),
        payloads: Arc::new(api::payloads::from_env()),
        metrics: Arc::new(api::observe::Metrics::default()),
        workos: api::workos::Workos::from_env(),
    };

    /* Claims held by workers that are not coming back. The run is safe either
    way — the engine resumes from the log — so this only makes it claimable
    again. Generous, because a worker that is merely slow must not have its
    work taken from under it. */
    match trazium_runtime::queue::release_stale(&state.pool, std::time::Duration::from_secs(300))
        .await
    {
        Ok(0) => {}
        Ok(n) => tracing::info!(claims = n, "released stale claims"),
        Err(e) => tracing::error!(error = %e, "could not release stale claims"),
    }

    /* Runs that were executing when this process (or its predecessor) stopped.
    Each continues from the first step that never completed — the difference
    between "we lost your run" and a pause nobody noticed. */
    match trazium_runtime::engine::resume_orphans(&state.pool, &state.payloads).await {
        Ok(0) => {}
        Ok(n) => tracing::info!(runs = n, "resumed interrupted runs"),
        Err(e) => tracing::error!(error = %e, "could not resume interrupted runs"),
    }

    /* The workers. How many is a deployment's business — the per-tenant limit
    is enforced when they claim, so more workers means more tenants served at
    once, never more slots for one of them. */
    let workers = std::env::var("TRAZIUM_WORKERS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(4);
    trazium_runtime::queue::start(&state.pool, &state.payloads, workers);
    tracing::info!("{workers} worker(s) draining the queue");

    /* Schedules. One ticker per process, and several processes ticking is fine:
    a claim moves the next firing before it hands a schedule over, so a
    firing belongs to exactly one of them. */
    api::runs::start_scheduler(state.pool.clone(), state.payloads.clone());
    tracing::info!("scheduler ticking");

    /* Runs past their organisation's retention window. Whole runs only — a
    chain with its first fifty events removed is a chain that no longer
    verifies, and a retention policy that manufactures divergences teaches
    customers to ignore them. */
    trazium_runtime::retention::start(state.pool.clone(), (*state.payloads).clone());
    tracing::info!("retention sweeping");

    let listener = tokio::net::TcpListener::bind(addr).await.expect("bind");
    tracing::info!("trazium-api listening on {addr}");
    /* With connect info, so the pre-auth limiter has an address to count
    against. Without it every caller in the world shares one bucket, which is
    a limiter that protects nobody and inconveniences everybody at once.

    Behind a proxy the socket is the proxy's, so production sets
    `TRAZIUM_CLIENT_IP_HEADER` to whatever that proxy stamps the real one in
    — and only that header is read, because anybody can send an
    `X-Forwarded-For`. */
    axum::serve(
        listener,
        api::router(state).into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .await
    .expect("serve");
}
