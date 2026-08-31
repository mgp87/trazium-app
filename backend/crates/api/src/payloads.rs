//! `GET /v1/payloads/{hash}` — the bytes behind an address.
//!
//! Two backends, one route. When the store can sign a URL the caller is
//! redirected to it and fetches straight from the bucket, so a 5 MB payload
//! never travels through the api at all. When it cannot — the filesystem
//! backend, which is what self-hosted and air-gapped installations run — the
//! api streams the bytes itself. The caller writes one piece of code either
//! way, and `trazium export` does not care where a customer's payloads live.
//!
//! The address is checked on the way out by the store, so a blob rewritten
//! where it lay is a 500 here and a named `seq` in `verify` — never a quiet
//! substitution.

use std::{sync::Arc, time::Duration};

use axum::{
    body::Body,
    extract::{Path, State},
    http::{StatusCode, header},
    response::{IntoResponse, Redirect, Response},
};
use trazium_core::payload::PayloadStore;

use crate::{
    auth::{Principal, Scope},
    error::{ApiError, ApiResult},
};

/// Long enough for a browser to follow a redirect and finish a large download,
/// short enough that a URL copied out of a network log is dead by the time
/// anyone reads it.
const SIGNED_URL_TTL: Duration = Duration::from_secs(300);

pub async fn get(
    State(store): State<Arc<PayloadStore>>,
    auth: Principal,
    Path(hash): Path<String>,
) -> ApiResult<Response> {
    auth.require(Scope::Read)?;

    /* The hash goes into a storage key, so it is validated as a hash and not
    merely escaped: 64 hex characters, nothing else, no traversal. */
    if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(ApiError::BadRequest(
            "a payload address is a 64-character blake3 hex digest".into(),
        ));
    }

    if let Some(url) = store.signed_url(&hash, SIGNED_URL_TTL) {
        return Ok(Redirect::temporary(&url).into_response());
    }

    let bytes = store.get(&hash).await?;
    Ok((
        StatusCode::OK,
        [
            // Canonical JSON is what the event hashed; that is what comes back.
            (header::CONTENT_TYPE, "application/json"),
            (
                header::CACHE_CONTROL,
                "private, max-age=31536000, immutable",
            ),
        ],
        Body::from(bytes),
    )
        .into_response())
}

/// Which backend this process runs, from the environment.
///
///   PAYLOAD_STORE_URL + _BUCKET + _ACCESS_KEY + _SECRET_KEY → a bucket
///   otherwise PAYLOAD_STORE_DIR                             → a directory
///
/// The bucket is R2 in production and the compose stack's MinIO in dev; the
/// variable names are the ones docker-compose.yml already sets.
///
/// The default is a directory, because that is the one that cannot be
/// misconfigured into someone else's bucket.
pub fn from_env() -> PayloadStore {
    let s3 = (
        std::env::var("PAYLOAD_STORE_URL"),
        std::env::var("PAYLOAD_STORE_BUCKET"),
        std::env::var("PAYLOAD_STORE_ACCESS_KEY"),
        std::env::var("PAYLOAD_STORE_SECRET_KEY"),
    );
    if let (Ok(endpoint), Ok(bucket), Ok(key), Ok(secret)) = s3 {
        let region = std::env::var("PAYLOAD_STORE_REGION").unwrap_or_else(|_| "auto".into());
        let store = trazium_core::payload::S3Store::new(&endpoint, &region, &bucket, &key, &secret)
            .expect("PAYLOAD_STORE_URL must be a URL");
        tracing::info!("payloads: s3 {endpoint}/{bucket}");
        return PayloadStore::S3(store);
    }

    let dir =
        std::env::var("PAYLOAD_STORE_DIR").unwrap_or_else(|_| "/var/lib/trazium/payloads".into());
    tracing::info!("payloads: filesystem {dir}");
    PayloadStore::Fs(trazium_core::payload::FsStore::new(dir))
}
