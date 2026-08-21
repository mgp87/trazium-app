//! `/v1/tokens` — the only way a token comes into existence or stops working.
//!
//! The secret is returned once, by the call that creates it, and is never
//! recoverable afterwards: what the database holds is an argon2 hash and the
//! prefix the UI shows. Revocation writes `revoked_at` instead of deleting the
//! row, because "who revoked this, and when" is part of the record — and
//! because `app_token_by_prefix` filters on it, the next request with that
//! token is already a 401.
//!
//! Every write here is scoped `admin`. A `deploy` token that could mint itself
//! an `admin` token would make scopes decorative.

use axum::{Json, extract::Path, extract::State};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    auth::{Auth, Scope, mint},
    db,
    error::{ApiError, ApiResult},
};

#[derive(Debug, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct ApiToken {
    pub id: Uuid,
    pub name: String,
    pub prefix: String,
    pub scopes: Vec<Scope>,
    pub created_by: String,
    pub created_at: DateTime<Utc>,
    pub last_used_at: Option<DateTime<Utc>>,
    pub expires_at: Option<DateTime<Utc>>,
}

const COLUMNS: &str = "id, name, prefix, scopes, created_by, created_at, last_used_at, expires_at";

/// `GET /v1/tokens` — the live tokens of this organisation, newest first.
pub async fn list(State(pool): State<PgPool>, auth: Auth) -> ApiResult<Json<Vec<ApiToken>>> {
    auth.require(Scope::Read)?;

    let mut tx = db::tenant_tx(&pool, &auth.org_id.to_string()).await?;
    let tokens = sqlx::query_as::<_, ApiToken>(&format!(
        "SELECT {COLUMNS} FROM api_tokens
         WHERE revoked_at IS NULL ORDER BY created_at DESC"
    ))
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;

    Ok(Json(tokens))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewToken {
    pub name: String,
    pub scopes: Vec<Scope>,
    /// `api` or `mcp` — the only thing this changes is the visible prefix.
    #[serde(default = "default_kind")]
    pub kind: String,
    pub expires_in_days: Option<i64>,
}

fn default_kind() -> String {
    "api".into()
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IssuedToken {
    pub token: ApiToken,
    /// Shown once. There is no endpoint that can return it again.
    pub secret: String,
}

/// `POST /v1/tokens`
pub async fn create(
    State(pool): State<PgPool>,
    auth: Auth,
    Json(input): Json<NewToken>,
) -> ApiResult<Json<IssuedToken>> {
    auth.require(Scope::Admin)?;

    let name = input.name.trim();
    if name.is_empty() {
        return Err(ApiError::BadRequest("a token needs a name".into()));
    }
    if input.scopes.is_empty() {
        return Err(ApiError::BadRequest(
            "a token needs at least one scope".into(),
        ));
    }
    if !matches!(input.kind.as_str(), "api" | "mcp") {
        return Err(ApiError::BadRequest("kind must be `api` or `mcp`".into()));
    }
    let expires_at = match input.expires_in_days {
        None => None,
        Some(days) if days > 0 => Some(Utc::now() + Duration::days(days)),
        Some(_) => {
            return Err(ApiError::BadRequest(
                "expiresInDays must be a positive number of days".into(),
            ));
        }
    };

    let minted = mint(&input.kind);

    let mut tx = db::tenant_tx(&pool, &auth.org_id.to_string()).await?;
    let token = sqlx::query_as::<_, ApiToken>(&format!(
        "INSERT INTO api_tokens (org_id, name, prefix, token_hash, scopes, created_by, expires_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7)
         RETURNING {COLUMNS}"
    ))
    .bind(auth.org_id)
    .bind(name)
    .bind(&minted.prefix)
    .bind(&minted.hash)
    .bind(&input.scopes)
    .bind(format!("token:{}", auth.token_id))
    .bind(expires_at)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;

    Ok(Json(IssuedToken {
        token,
        secret: minted.secret,
    }))
}

/// `DELETE /v1/tokens/{id}` — takes effect on the next request that presents it.
pub async fn revoke(
    State(pool): State<PgPool>,
    auth: Auth,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<serde_json::Value>> {
    auth.require(Scope::Admin)?;

    let mut tx = db::tenant_tx(&pool, &auth.org_id.to_string()).await?;
    let done = sqlx::query(
        "UPDATE api_tokens SET revoked_at = now(), revoked_by = $2
         WHERE id = $1 AND revoked_at IS NULL",
    )
    .bind(id)
    .bind(format!("token:{}", auth.token_id))
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    /* RLS makes another tenant's token indistinguishable from one that never
    existed, which is the right answer to give: a 404 either way. */
    if done.rows_affected() == 0 {
        return Err(ApiError::NotFound);
    }
    Ok(Json(serde_json::json!({ "revoked": id })))
}

/// `GET /v1/me` — the smoke test: who am I, and what may I do?
pub async fn me(State(pool): State<PgPool>, auth: Auth) -> ApiResult<Json<serde_json::Value>> {
    let mut tx = db::tenant_tx(&pool, &auth.org_id.to_string()).await?;
    let org: Option<(Uuid, String, String, String)> =
        sqlx::query_as("SELECT id, name, slug, plan FROM orgs WHERE id = $1")
            .bind(auth.org_id)
            .fetch_optional(&mut *tx)
            .await?;
    tx.commit().await?;

    let (id, name, slug, plan) = org.ok_or(ApiError::NotFound)?;
    Ok(Json(serde_json::json!({
        "org": { "id": id, "name": name, "slug": slug, "plan": plan },
        "token": { "id": auth.token_id, "scopes": auth.scopes },
    })))
}
