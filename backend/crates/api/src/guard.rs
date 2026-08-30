//! What every request passes through before it reaches a handler.
//!
//! Two things live here, and both are about a caller nobody has identified
//! yet.
//!
//! **A budget per address.** Verifying an API key costs an argon2 hash, which
//! is expensive on purpose — that is the whole point of argon2. But the cost
//! is paid before anyone knows whether the token is real, so without a limit
//! in front of it a stranger can make this process do that work as fast as
//! they can send bytes, from one connection, with no credential at all. The
//! per-credential limiter cannot help: it runs after the hash it is meant to
//! protect. So this one keys on the address, which is the only thing a request
//! has before it has a name.
//!
//! It is deliberately loose. A busy customer's CI pushing definitions, a
//! worker polling, a browser opening a dashboard with a dozen panels — all of
//! that is ordinary traffic and must not trip. What it stops is the shape
//! nothing legitimate has: thousands of requests a minute from one place.
//!
//! **Headers.** The API answers JSON to programs, so most browser hardening is
//! beside the point — but `nosniff` and a referrer policy cost nothing, and a
//! JSON endpoint that a browser can be talked into treating as a document is
//! how an XSS finds a home. HSTS is set for the deployments that terminate TLS
//! in front of this; a browser ignores it over plain HTTP, which is the
//! correct behaviour and not a reason to leave it out.

use axum::{
    extract::{ConnectInfo, Request, State},
    http::{HeaderValue, header},
    middleware::Next,
    response::Response,
};
use std::net::SocketAddr;

use crate::{auth::AppState, error::ApiError};

/// Requests per minute per address, before anybody is identified.
///
/// High enough that no real client meets it: a dashboard with a dozen panels
/// refreshing every few seconds is two orders of magnitude below. Low enough
/// that a single source cannot spend this process's CPU on argon2 all day.
pub const PER_SOURCE_PER_MINUTE: u32 = 600;

/// The address to hold responsible.
///
/// Behind a proxy the socket belongs to the proxy, so the real address arrives
/// in a header — but only the header the proxy itself sets, named explicitly
/// by configuration. `X-Forwarded-For` is not read by default: anybody can
/// send one, and trusting it would let a caller pick their own bucket, which
/// is worse than having no limiter at all because it looks like having one.
fn source_of(req: &Request) -> String {
    if let Ok(header_name) = std::env::var("TRAZIUM_CLIENT_IP_HEADER")
        && let Some(value) = req.headers().get(&header_name)
        && let Ok(text) = value.to_str()
        /* One address, not a list. A trusted proxy sets exactly one; a comma
        means somebody appended to it, and the safe reading of an unexpected
        shape is to fall through to the socket. */
        && !text.contains(',')
        && !text.trim().is_empty()
    {
        return text.trim().to_string();
    }

    req.extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ConnectInfo(addr)| addr.ip().to_string())
        /* No address at all happens in tests, which drive the router
        directly. One shared bucket for those is right: they are one caller. */
        .unwrap_or_else(|| "unknown".into())
}

pub async fn throttle(
    State(state): State<AppState>,
    req: Request,
    next: Next,
) -> Result<Response, ApiError> {
    state.sources.check_source(&source_of(&req))?;
    Ok(next.run(req).await)
}

/// Headers on every answer, set where they are not already.
///
/// `if_not_present`, because a handler that chose its own — the payload store
/// picking a long immutable cache for content-addressed bytes — knows more
/// about its answer than this does.
pub async fn headers(req: Request, next: Next) -> Response {
    let mut res = next.run(req).await;
    let out = res.headers_mut();

    for (name, value) in [
        // A JSON body a browser can be talked into treating as a document is
        // where an XSS finds a home.
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::X_FRAME_OPTIONS, "DENY"),
        // Nothing here should ever be a referrer: a run id in a URL is a
        // customer's data, and it must not travel to whatever they click next.
        (header::REFERRER_POLICY, "no-referrer"),
        (
            header::STRICT_TRANSPORT_SECURITY,
            "max-age=31536000; includeSubDomains",
        ),
    ] {
        if !out.contains_key(&name) {
            out.insert(name, HeaderValue::from_static(value));
        }
    }

    /* An answer here is a tenant's data, and a shared cache holding it is a
    tenant's data in somebody else's hands. The payload route sets its own —
    private and immutable, which is safe because the URL is the hash. */
    if !out.contains_key(header::CACHE_CONTROL) {
        out.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    res
}
