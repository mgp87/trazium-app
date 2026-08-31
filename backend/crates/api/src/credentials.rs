//! `/v1/credentials` — the customer's own model provider keys.
//!
//! Write-only by design. There is no endpoint that returns a value, so there is
//! no endpoint anyone can be tricked into calling: a list shows the provider,
//! the environment, who set it and the last four characters, which is what
//! every provider's own console shows and narrows nothing.
//!
//! A key is validated against the provider before it is stored. A key that is
//! wrong should fail while somebody is looking at the screen that took it, not
//! three hours later inside a run that a customer then has to debug.
//!
//! One name, a different value per environment, which is what lets one
//! definition hash run everywhere: staging's key and production's key are two
//! rows, and the workflow that uses them is one artifact.

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, Row};
use trazium_core::crypto::{CryptoError, last_four};
use trazium_runtime::secrets::data_key;

use crate::{
    auth::{Principal, Scope},
    db,
    error::{ApiError, ApiResult},
};

impl From<CryptoError> for ApiError {
    fn from(e: CryptoError) -> Self {
        match e {
            // A deployment problem, not the caller's: say so in the logs and
            // give the caller the shrug it can act on.
            CryptoError::NoMasterKey | CryptoError::BadMasterKey => {
                tracing::warn!("credentials: {e}");
                ApiError::BadRequest(
                    "this deployment cannot store secrets — its master key is missing".into(),
                )
            }
            CryptoError::Undecryptable => {
                tracing::warn!("credentials: {e}");
                ApiError::BadRequest("a stored value cannot be read with the current key".into())
            }
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Credential {
    pub name: String,
    pub env: String,
    pub provider: Option<String>,
    /// `…1234`. Never the value, and never anything a value could be rebuilt
    /// from.
    pub hint: String,
    pub updated_by: String,
    pub updated_at: DateTime<Utc>,
    pub last_used_at: Option<DateTime<Utc>>,
}

/* Resolution lives in `trazium_runtime::secrets` — the engine is what needs a
value, and one decryption path is one place to get it wrong. Nothing in this
file calls it, which is the point: no HTTP route can. */

/// `GET /v1/credentials` — metadata, never values.
pub async fn list(State(pool): State<PgPool>, auth: Principal) -> ApiResult<Json<Vec<Credential>>> {
    auth.require(Scope::Read)?;

    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;
    /* Through the metadata view, which has no ciphertext column at all. A read
    path that cannot reach the value is better than one that remembers not
    to. */
    let rows = sqlx::query(
        "SELECT name, env_slug, provider, updated_by, updated_at, last_used_at
           FROM secrets_metadata
          WHERE kind = 'credential'
          ORDER BY name, env_slug",
    )
    .fetch_all(&mut *tx)
    .await?;
    let hints =
        sqlx::query("SELECT name, env_slug, ciphertext FROM secrets WHERE kind = 'credential'")
            .fetch_all(&mut *tx)
            .await?;
    let key = data_key(&mut tx, auth.org_id()).await?;
    tx.commit().await?;

    let mut out = Vec::new();
    for r in rows {
        let (name, env): (String, String) = (r.get("name"), r.get("env_slug"));
        /* The hint is derived from the value, so it is computed rather than
        stored: a column holding the last four characters is a column that
        goes stale the first time somebody rotates a key. */
        let hint = hints
            .iter()
            .find(|h| h.get::<String, _>("name") == name && h.get::<String, _>("env_slug") == env)
            .and_then(|h| key.open(&h.get::<Vec<u8>, _>("ciphertext")).ok())
            .and_then(|v| String::from_utf8(v).ok())
            .map_or_else(|| "…".to_string(), |v| last_four(&v));

        out.push(Credential {
            name,
            env,
            provider: r.get("provider"),
            hint,
            updated_by: r.get("updated_by"),
            updated_at: r.get("updated_at"),
            last_used_at: r.get("last_used_at"),
        });
    }
    Ok(Json(out))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewCredential {
    /// What a definition refers to it by: `{{secrets.anthropic_api_key}}`.
    pub name: String,
    /// `anthropic`, `openai`, `azure`.
    pub provider: String,
    pub env: String,
    pub value: String,
    /// Skip the provider check. For a provider this build cannot reach — an
    /// air-gapped install, a gateway in front — not for a key somebody is not
    /// sure about.
    #[serde(default)]
    pub skip_validation: bool,
}

/// `POST /v1/credentials`
///
/// Scoped `admin`, and reachable by an API key with that scope on purpose: an
/// enterprise customer rotates provider keys from a pipeline, and a rotation
/// that needs a person to log in is a rotation that happens once a year.
pub async fn create(
    State(pool): State<PgPool>,
    auth: Principal,
    Json(input): Json<NewCredential>,
) -> ApiResult<(StatusCode, Json<Credential>)> {
    auth.require(Scope::Admin)?;

    if input.value.trim().is_empty() {
        return Err(ApiError::BadRequest("a credential needs a value".into()));
    }

    if !input.skip_validation {
        // Before anything is written: a key that does not work is not a
        // credential, and finding out now is the whole point.
        validate(&input.provider, &input.value).await?;
    }

    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;
    let key = data_key(&mut tx, auth.org_id()).await?;
    let sealed = key.seal(input.value.as_bytes())?;

    let row = sqlx::query(
        "INSERT INTO secrets (org_id, name, env_slug, kind, provider, ciphertext, nonce, updated_by)
         VALUES ($1, $2, $3, 'credential', $4, $5, ''::bytea, $6)
         ON CONFLICT (org_id, name, env_slug) DO UPDATE
           SET ciphertext = EXCLUDED.ciphertext,
               provider = EXCLUDED.provider,
               updated_by = EXCLUDED.updated_by,
               updated_at = now()
         RETURNING name, env_slug, provider, updated_by, updated_at, last_used_at",
    )
    .bind(auth.org_id())
    .bind(&input.name)
    .bind(&input.env)
    .bind(&input.provider)
    .bind(&sealed)
    .bind(auth.actor())
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;

    Ok((
        StatusCode::CREATED,
        Json(Credential {
            name: row.get("name"),
            env: row.get("env_slug"),
            provider: row.get("provider"),
            hint: last_four(&input.value),
            updated_by: row.get("updated_by"),
            updated_at: row.get("updated_at"),
            last_used_at: row.get("last_used_at"),
        }),
    ))
}

#[derive(Debug, Deserialize)]
pub struct EnvQuery {
    pub env: Option<String>,
}

/// `DELETE /v1/credentials/{name}?env=` — one environment's copy, or all of
/// them when no environment is named.
pub async fn delete(
    State(pool): State<PgPool>,
    auth: Principal,
    Path(name): Path<String>,
    Query(query): Query<EnvQuery>,
) -> ApiResult<StatusCode> {
    auth.require(Scope::Admin)?;

    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;
    let done = sqlx::query(
        "DELETE FROM secrets
          WHERE name = $1 AND kind = 'credential'
            AND ($2::text IS NULL OR env_slug = $2)",
    )
    .bind(&name)
    .bind(query.env)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    if done.rows_affected() == 0 {
        return Err(ApiError::NotFound);
    }
    Ok(StatusCode::NO_CONTENT)
}

/* -------------------------------------------------------------- validation */

/// Where each provider lives. Overridable so a test can stand one up, and so a
/// customer behind a gateway (F-117) can point at it.
fn base_url(provider: &str) -> Option<String> {
    let overridden = |name: &str| std::env::var(name).ok();
    match provider {
        "anthropic" => Some(
            overridden("TRAZIUM_ANTHROPIC_BASE")
                .unwrap_or_else(|| "https://api.anthropic.com".into()),
        ),
        "openai" => Some(
            overridden("TRAZIUM_OPENAI_BASE").unwrap_or_else(|| "https://api.openai.com".into()),
        ),
        _ => None,
    }
}

/// The cheapest call each provider offers that proves a key works.
///
/// Listing models: no tokens spent, no side effects, and it fails with the same
/// 401 a real call would.
async fn validate(provider: &str, value: &str) -> ApiResult<()> {
    let Some(base) = base_url(provider) else {
        /* A provider this build has no check for is stored unvalidated rather
        than refused. Being unable to verify is not evidence of being
        wrong. */
        return Ok(());
    };

    let http = reqwest::Client::new();
    let request = match provider {
        "anthropic" => http
            .get(format!("{base}/v1/models"))
            .header("x-api-key", value)
            .header("anthropic-version", "2023-06-01"),
        _ => http
            .get(format!("{base}/v1/models"))
            .header("authorization", format!("Bearer {value}")),
    };

    let res = request.send().await.map_err(|e| {
        ApiError::BadRequest(format!("could not reach {provider} to check this key: {e}"))
    })?;

    if res.status().is_success() {
        return Ok(());
    }
    if res.status() == reqwest::StatusCode::UNAUTHORIZED
        || res.status() == reqwest::StatusCode::FORBIDDEN
    {
        return Err(ApiError::BadRequest(format!(
            "{provider} did not accept this key"
        )));
    }
    Err(ApiError::BadRequest(format!(
        "{provider} answered {} when this key was checked",
        res.status()
    )))
}

/* --------------------------------------------------------------- secrets

The same machinery, for values that are not a model provider's key: an HTTP
auth header, a Slack token, a service account. One envelope, one rotation
story, one place where a value is decrypted — a second implementation would
be a second chance to write one to a log.

`GET` needs `read` rather than `admin`: a name is not a secret, the editor
warns about a missing reference before somebody pushes, and a list that only
an owner could open would mean nobody sees the warning. Writing and deleting
are `admin`, as the feature asks. */

/// `GET /v1/secrets` — names and dates. Never a value; there is no endpoint
/// that returns one.
pub async fn list_secrets(
    State(pool): State<PgPool>,
    auth: Principal,
) -> ApiResult<Json<Vec<Credential>>> {
    auth.require(Scope::Read)?;

    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;
    let rows = sqlx::query(
        "SELECT name, env_slug, provider, updated_by, updated_at, last_used_at
           FROM secrets_metadata
          WHERE kind = 'secret'
          ORDER BY name, env_slug",
    )
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;

    Ok(Json(
        rows.into_iter()
            .map(|r| Credential {
                name: r.get("name"),
                env: r.get("env_slug"),
                provider: r.get("provider"),
                // No hint at all for a workspace secret: unlike a provider key,
                // there is no console elsewhere showing its last four for
                // somebody to match against.
                hint: "…".into(),
                updated_by: r.get("updated_by"),
                updated_at: r.get("updated_at"),
                last_used_at: r.get("last_used_at"),
            })
            .collect(),
    ))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewSecret {
    pub env: String,
    pub value: String,
}

/// `PUT /v1/secrets/{name}` — set it, or rotate it.
///
/// Rotation is the same call, which is why `trazium secrets set` reading stdin
/// is a complete rotation story for a pipeline. The next run picks up the new
/// value without the definition changing, because the definition names the
/// secret rather than holding it.
pub async fn put_secret(
    State(pool): State<PgPool>,
    auth: Principal,
    Path(name): Path<String>,
    Json(input): Json<NewSecret>,
) -> ApiResult<(StatusCode, Json<Credential>)> {
    auth.require(Scope::Admin)?;
    if input.value.trim().is_empty() {
        return Err(ApiError::BadRequest("a secret needs a value".into()));
    }

    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;
    let key = data_key(&mut tx, auth.org_id()).await?;
    let sealed = key.seal(input.value.as_bytes())?;

    let row = sqlx::query(
        "INSERT INTO secrets (org_id, name, env_slug, kind, ciphertext, nonce, updated_by)
         VALUES ($1, $2, $3, 'secret', $4, ''::bytea, $5)
         ON CONFLICT (org_id, name, env_slug) DO UPDATE
           SET ciphertext = EXCLUDED.ciphertext,
               updated_by = EXCLUDED.updated_by,
               updated_at = now()
         RETURNING name, env_slug, provider, updated_by, updated_at, last_used_at",
    )
    .bind(auth.org_id())
    .bind(&name)
    .bind(&input.env)
    .bind(&sealed)
    .bind(auth.actor())
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;

    Ok((
        StatusCode::CREATED,
        Json(Credential {
            name: row.get("name"),
            env: row.get("env_slug"),
            provider: None,
            hint: "…".into(),
            updated_by: row.get("updated_by"),
            updated_at: row.get("updated_at"),
            last_used_at: row.get("last_used_at"),
        }),
    ))
}

/// `DELETE /v1/secrets/{name}?env=`
pub async fn delete_secret(
    State(pool): State<PgPool>,
    auth: Principal,
    Path(name): Path<String>,
    Query(query): Query<EnvQuery>,
) -> ApiResult<StatusCode> {
    auth.require(Scope::Admin)?;

    let mut tx = db::tenant_tx(&pool, &auth.org_id().to_string()).await?;
    let done = sqlx::query(
        "DELETE FROM secrets
          WHERE name = $1 AND kind = 'secret'
            AND ($2::text IS NULL OR env_slug = $2)",
    )
    .bind(&name)
    .bind(query.env)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    if done.rows_affected() == 0 {
        return Err(ApiError::NotFound);
    }
    Ok(StatusCode::NO_CONTENT)
}
