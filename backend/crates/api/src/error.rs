//! One error shape for the whole of `/v1`: `{"code": "...", "message": "..."}`.
//!
//! The code is the stable part — clients branch on it, and it is what the docs
//! and the CLI's exit codes are written against. The message is for a human
//! reading a terminal and may be reworded at any time.
//!
//! Nothing here ever repeats back what the caller sent (a token, a payload):
//! error text ends up in logs, and a log is not where secrets go.

use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::json;

#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("authentication required")]
    Unauthenticated,

    #[error("this token cannot perform that action")]
    Forbidden { scope: &'static str },

    #[error("not found")]
    NotFound,

    /// An API key reached an endpoint that only a person may use. Named
    /// separately from a scope refusal because the answer is not "get a better
    /// key" — it is "a key cannot do this at all".
    #[error("this endpoint is for signed-in people; an API key cannot use it")]
    KeyPlane,

    /// A verified session that names no organisation. WorkOS can issue one
    /// before the person has picked which organisation they are acting in.
    #[error("this session is not scoped to an organisation")]
    NoOrganisation,

    /// A role question rather than a scope one: some acts are an owner's
    /// whether or not a token says `admin`.
    #[error("only an owner can do this")]
    NotOwner,

    /// The plan's monthly allowance is spent. Distinct from a rate limit: one
    /// says "not so fast" and clears in a minute, the other says "not this
    /// month" and needs somebody to decide something.
    #[error("{0}")]
    QuotaExceeded(String),

    #[error("{0}")]
    BadRequest(String),

    /// The name is taken. Distinct from a bad request because the caller sent
    /// nothing wrong — somebody else got there first, and the fix is a
    /// different name rather than a corrected field.
    #[error("{0}")]
    Conflict(String),

    #[error("too many requests")]
    RateLimited,

    /// Anything the caller cannot act on. The cause is logged, never returned.
    #[error("internal error")]
    Internal(#[from] sqlx::Error),

    /// A server-side failure the caller cannot act on, carrying a cause for the
    /// log. Like `Internal`, but for the store, canonicalisation and other
    /// non-database faults that have no `sqlx::Error` to wrap.
    #[error("{0}")]
    Server(String),

    /// The bytes behind a hash could not be produced. `NotFound` is the
    /// caller's problem; everything else is ours.
    #[error("payload store")]
    Payload(#[from] trazium_core::payload::PayloadError),
}

impl ApiError {
    fn parts(&self) -> (StatusCode, &'static str, String) {
        match self {
            Self::Unauthenticated => (
                StatusCode::UNAUTHORIZED,
                "unauthenticated",
                self.to_string(),
            ),
            Self::Forbidden { scope } => (
                StatusCode::FORBIDDEN,
                "forbidden",
                format!("this token needs the `{scope}` scope"),
            ),
            Self::NotFound => (StatusCode::NOT_FOUND, "not_found", self.to_string()),
            Self::KeyPlane => (StatusCode::FORBIDDEN, "wrong_credential", self.to_string()),
            Self::NoOrganisation => (StatusCode::FORBIDDEN, "no_organisation", self.to_string()),
            Self::NotOwner => (StatusCode::FORBIDDEN, "not_owner", self.to_string()),
            Self::QuotaExceeded(m) => (StatusCode::PAYMENT_REQUIRED, "quota_exceeded", m.clone()),
            Self::BadRequest(m) => (StatusCode::BAD_REQUEST, "bad_request", m.clone()),
            Self::Conflict(m) => (StatusCode::CONFLICT, "conflict", m.clone()),
            Self::RateLimited => (
                StatusCode::TOO_MANY_REQUESTS,
                "rate_limited",
                self.to_string(),
            ),
            Self::Payload(trazium_core::payload::PayloadError::NotFound(hash)) => (
                StatusCode::NOT_FOUND,
                "not_found",
                format!("no payload stored for {hash}"),
            ),
            Self::Payload(e) => {
                tracing::warn!("payload store: {e}");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal",
                    "internal error".to_string(),
                )
            }
            Self::Internal(e) => {
                // The caller gets a shrug; the operator gets the cause.
                tracing::warn!("internal error: {e}");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal",
                    "internal error".to_string(),
                )
            }
            Self::Server(cause) => {
                tracing::warn!("server error: {cause}");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal",
                    "internal error".to_string(),
                )
            }
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, code, message) = self.parts();
        let mut res = (status, Json(json!({ "code": code, "message": message }))).into_response();

        /* 401 without this header is a protocol violation, and it is what tells
        a CLI to prompt for `trazium login` rather than to retry. */
        if status == StatusCode::UNAUTHORIZED {
            res.headers_mut().insert(
                axum::http::header::WWW_AUTHENTICATE,
                axum::http::HeaderValue::from_static("Bearer realm=\"trazium\""),
            );
        }
        res
    }
}

pub type ApiResult<T> = Result<T, ApiError>;
