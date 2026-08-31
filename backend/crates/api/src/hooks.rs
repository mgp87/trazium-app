//! Webhooks: the door the outside world knocks on.
//!
//! One opaque token per workflow *and* environment. Staging must not be able to
//! trigger production, and a URL that leaked from one is not a URL into the
//! other. The token is the credential — that is how every webhook sender works
//! — so it carries the same entropy an API key does, and rotating it is
//! deleting the row and making another.
//!
//! The optional shared secret adds HMAC-SHA256 over the exact request body, for
//! senders that can sign and customers who want the URL alone not to be enough.
//! Signatures are compared in constant time: a comparison that returns early
//! tells an attacker how much of a forgery was right.
//!
//! Managing hooks is scoped `deploy`, not `read`. A hook URL is a way to make
//! production run something, and handing it out is closer to promoting than to
//! looking.

use std::sync::Arc;

use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
};
use chrono::{DateTime, Utc};
use hmac::{Hmac, Mac};
use serde::Serialize;
use sha2::Sha256;
use sqlx::{PgPool, Row};
use trazium_core::payload::PayloadStore;
use uuid::Uuid;

use crate::{
    auth::{Principal, Scope, mint},
    db,
    error::{ApiError, ApiResult},
    runs,
};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Webhook {
    pub workflow: String,
    pub env: String,
    /// The whole URL, ready to paste into whatever is going to call it.
    pub url: String,
    /// Present when the customer configured signing. Not a secret that is shown
    /// once: the sender needs it to sign every request, so it is readable by
    /// anyone who could rotate it anyway.
    pub secret: Option<String>,
    pub created_by: String,
    pub created_at: DateTime<Utc>,
    pub last_called_at: Option<DateTime<Utc>>,
}

/// Where this deployment tells customers it lives. The api cannot know its own
/// public URL — it is behind whatever the customer's ingress is — so it is
/// configuration, with a dev default that is right for the compose stack.
fn public_base() -> String {
    std::env::var("TRAZIUM_PUBLIC_URL").unwrap_or_else(|_| "http://localhost:8080".into())
}

fn row_to_hook(r: &sqlx::postgres::PgRow) -> Webhook {
    Webhook {
        workflow: r.get("workflow_slug"),
        env: r.get("env_slug"),
        url: format!("{}/v1/hooks/{}", public_base(), r.get::<String, _>("token")),
        secret: r.get("secret"),
        created_by: r.get("created_by"),
        created_at: r.get("created_at"),
        last_called_at: r.get("last_called_at"),
    }
}

const COLUMNS: &str =
    "workflow_slug, env_slug, token, secret, created_by, created_at, last_called_at";

/// `GET /v1/workflows/{slug}/hooks`
pub async fn list(
    State(pool): State<PgPool>,
    auth: Principal,
    Path(slug): Path<String>,
) -> ApiResult<Json<Vec<Webhook>>> {
    auth.require(Scope::Deploy)?;

    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;
    let rows = sqlx::query(&format!(
        "SELECT {COLUMNS} FROM webhooks WHERE workflow_slug = $1 ORDER BY env_slug"
    ))
    .bind(&slug)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;

    Ok(Json(rows.iter().map(row_to_hook).collect()))
}

/// `PUT /v1/workflows/{slug}/hooks/{env}` — create the hook, or rotate it.
///
/// Rotating is the same call: a new token, a new secret, and the previous URL
/// stops working immediately. There is no "revoke" that leaves a workflow with
/// no way in — a customer who wants that deletes the hook.
pub async fn create(
    State(pool): State<PgPool>,
    auth: Principal,
    Path((slug, env)): Path<(String, String)>,
) -> ApiResult<Json<Webhook>> {
    auth.require(Scope::Deploy)?;

    let token = mint("hook").secret;
    let secret = mint("sig").secret;

    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;
    let row = sqlx::query(&format!(
        "INSERT INTO webhooks (org_id, workflow_slug, env_slug, token, secret, created_by)
         VALUES ($1, $2, $3, $4, $5, $6)
         ON CONFLICT (org_id, workflow_slug, env_slug) DO UPDATE
           SET token = EXCLUDED.token,
               secret = EXCLUDED.secret,
               created_by = EXCLUDED.created_by,
               created_at = now(),
               last_called_at = NULL
         RETURNING {COLUMNS}"
    ))
    .bind(auth.org_id())
    .bind(&slug)
    .bind(&env)
    .bind(&token)
    .bind(&secret)
    .bind(auth.actor())
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;

    Ok(Json(row_to_hook(&row)))
}

/// `DELETE /v1/workflows/{slug}/hooks/{env}`
pub async fn delete(
    State(pool): State<PgPool>,
    auth: Principal,
    Path((slug, env)): Path<(String, String)>,
) -> ApiResult<StatusCode> {
    auth.require(Scope::Deploy)?;

    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;
    let done = sqlx::query("DELETE FROM webhooks WHERE workflow_slug = $1 AND env_slug = $2")
        .bind(&slug)
        .bind(&env)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;

    if done.rows_affected() == 0 {
        return Err(ApiError::NotFound);
    }
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /v1/hooks/{token}` — the door itself.
///
/// Public: the caller is a system somewhere holding a URL, and there is no
/// token of ours for it to present. The URL is the credential, the signature is
/// the second factor when the customer configured one, and the answer to
/// anything wrong is the same 404 — a probe learning the difference between
/// "no such hook" and "wrong signature" learns which URLs are real.
pub async fn receive(
    State(pool): State<PgPool>,
    State(store): State<Arc<PayloadStore>>,
    Path(token): Path<String>,
    headers: HeaderMap,
    body: String,
) -> ApiResult<(StatusCode, Json<serde_json::Value>)> {
    let hook: Option<(Uuid, String, String, Option<String>)> = sqlx::query_as(
        "SELECT out_org_id, out_workflow, out_env, out_secret FROM app_webhook_by_token($1)",
    )
    .bind(&token)
    .fetch_optional(&pool)
    .await?;

    let Some((org_id, workflow, env, secret)) = hook else {
        return Err(ApiError::NotFound);
    };

    if let Some(secret) = secret.as_deref() {
        let presented = headers
            .get("x-trazium-signature")
            .and_then(|v| v.to_str().ok())
            .map(|v| v.trim_start_matches("sha256=").to_string())
            .unwrap_or_default();
        if !signature_matches(secret, body.as_bytes(), &presented) {
            return Err(ApiError::NotFound);
        }
    }

    /* Whatever arrived is the run's input. A body that is not JSON is not an
    error — plenty of systems post form data or plain text — it is a string
    the workflow can read. */
    let input: serde_json::Value =
        serde_json::from_str(&body).unwrap_or_else(|_| serde_json::Value::String(body.clone()));

    let mut tx = db::tenant_tx(&pool, &org_id.to_string()).await?;
    let id = runs::start_run(
        &mut tx,
        &store,
        runs::Start {
            org_id,
            actor: &format!("webhook:{workflow}@{env}"),
            workflow: &workflow,
            env: &env,
            trigger: "webhook",
            input,
            cassette: None,
            faults: None,
        },
    )
    .await?;
    sqlx::query("UPDATE webhooks SET last_called_at = now() WHERE token = $1")
        .bind(&token)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;

    /* 202: the run exists and is queued. A sender that waits for a workflow to
    finish is a sender that times out on the first slow one. */
    Ok((
        StatusCode::ACCEPTED,
        Json(serde_json::json!({ "runId": id })),
    ))
}

/// Constant-time comparison of the presented signature against the expected
/// one. `Mac::verify_slice` does the comparing, which is the point of using it
/// rather than formatting a hex string and `==`.
fn signature_matches(secret: &str, body: &[u8], presented: &str) -> bool {
    let Ok(bytes) = hex_to_bytes(presented) else {
        return false;
    };
    let Ok(mut mac) = Hmac::<Sha256>::new_from_slice(secret.as_bytes()) else {
        return false;
    };
    mac.update(body);
    mac.verify_slice(&bytes).is_ok()
}

fn hex_to_bytes(hex: &str) -> Result<Vec<u8>, ()> {
    if !hex.len().is_multiple_of(2) {
        return Err(());
    }
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).map_err(|_| ()))
        .collect()
}

/// What a sender must compute. Public so the docs example and the tests use the
/// same code the server verifies with.
pub fn sign(secret: &str, body: &[u8]) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("hmac takes any key");
    mac.update(body);
    mac.finalize()
        .into_bytes()
        .iter()
        .fold(String::new(), |mut acc, b| {
            use std::fmt::Write as _;
            let _ = write!(acc, "{b:02x}");
            acc
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_signature_is_accepted_only_for_the_body_it_signed() {
        let secret = "shhh";
        let body = br#"{"candidate":"ada"}"#;
        let signed = sign(secret, body);

        assert!(signature_matches(secret, body, &signed));
        assert!(
            signature_matches(
                secret,
                body,
                &format!("sha256={signed}").replace("sha256=", "")
            ),
            "the prefix is stripped before this point"
        );

        assert!(
            !signature_matches(secret, br#"{"candidate":"grace"}"#, &signed),
            "a signature for one body must not accept another"
        );
        assert!(!signature_matches("different", body, &signed));
        assert!(
            !signature_matches(secret, body, ""),
            "no signature is not a match"
        );
        assert!(
            !signature_matches(secret, body, "not hex at all"),
            "and neither is nonsense"
        );
        assert!(
            !signature_matches(secret, body, &signed[..signed.len() - 2]),
            "nor a truncated one"
        );
    }
}
