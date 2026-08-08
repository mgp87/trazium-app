//! The API process. Currently one route: the health check the container's
//! HEALTHCHECK and compose's `depends_on: service_healthy` both wait on.

use std::net::SocketAddr;

use axum::{routing::get, Router};

#[tokio::main]
async fn main() {
    let listen = std::env::var("TRAZIUM_LISTEN").unwrap_or_else(|_| "0.0.0.0:8080".into());
    let addr: SocketAddr = listen.parse().expect("TRAZIUM_LISTEN must be host:port");

    // ponytail: liveness only — it answers "the process is up", not "Postgres
    // and the cache are reachable". A /v1/ready that pings both belongs here
    // once the api actually holds those pools.
    let app = Router::new().route("/v1/health", get(|| async { "ok" }));

    let listener = tokio::net::TcpListener::bind(addr).await.expect("bind");
    println!("trazium-api listening on {addr}");
    axum::serve(listener, app).await.expect("serve");
}
