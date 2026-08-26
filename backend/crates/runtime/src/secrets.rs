//! Reading a secret back, which is the one thing that returns plaintext.
//!
//! Envelope encryption lives in `trazium_core::crypto`; this is where a tenant's
//! data key is fetched or created, and where a stored value is opened. It lives
//! in the runtime because the engine is what needs a value — immediately before
//! the node that uses it runs, and never a moment earlier.
//!
//! Nothing here logs a value, and nothing returns one to HTTP. The api writes
//! secrets and lists their metadata; the engine reads them.

use sqlx::{PgConnection, Row};
use trazium_core::crypto::DataKey;
use uuid::Uuid;

use crate::EngineError;

/// The tenant's data key, made on first use.
///
/// One key per tenant is what keeps a compromise to one customer, and what
/// makes rotating the master key a row per tenant rather than a row per secret.
pub async fn data_key(tx: &mut PgConnection, org_id: Uuid) -> Result<DataKey, EngineError> {
    let existing: Option<Vec<u8>> =
        sqlx::query_scalar("SELECT wrapped_data_key FROM tenant_keys WHERE org_id = $1")
            .bind(org_id)
            .fetch_optional(&mut *tx)
            .await?;

    if let Some(wrapped) = existing {
        return Ok(DataKey::unwrap_from(&wrapped)?);
    }

    let key = DataKey::generate();
    sqlx::query(
        "INSERT INTO tenant_keys (org_id, wrapped_data_key) VALUES ($1, $2)
         ON CONFLICT (org_id) DO NOTHING",
    )
    .bind(org_id)
    .bind(key.wrap()?)
    .execute(&mut *tx)
    .await?;

    /* Another request may have created it first. Read back rather than assume:
    two data keys for one tenant would mean half its secrets unreadable. */
    let wrapped: Vec<u8> =
        sqlx::query_scalar("SELECT wrapped_data_key FROM tenant_keys WHERE org_id = $1")
            .bind(org_id)
            .fetch_one(&mut *tx)
            .await?;
    Ok(DataKey::unwrap_from(&wrapped)?)
}

/// Resolve one secret's value.
///
/// The only path that returns plaintext, and it is not reachable over HTTP:
/// there is no endpoint that calls it, only the engine, immediately before the
/// node that needs the value runs.
pub async fn resolve(
    tx: &mut PgConnection,
    org_id: Uuid,
    name: &str,
    env: &str,
) -> Result<Option<String>, EngineError> {
    let row = sqlx::query(
        "SELECT ciphertext FROM secrets
          WHERE name = $1 AND env_slug = $2",
    )
    .bind(name)
    .bind(env)
    .fetch_optional(&mut *tx)
    .await?;

    let Some(row) = row else { return Ok(None) };
    let key = data_key(&mut *tx, org_id).await?;
    let plain = key.open(&row.get::<Vec<u8>, _>("ciphertext"))?;

    sqlx::query("UPDATE secrets SET last_used_at = now() WHERE name = $1 AND env_slug = $2")
        .bind(name)
        .bind(env)
        .execute(&mut *tx)
        .await?;

    Ok(String::from_utf8(plain).ok())
}
