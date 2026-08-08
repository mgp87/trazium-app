//! Postgres: the pool the api serves from, the migrator, and the one helper
//! that every tenant-scoped query in this codebase must go through.
//!
//! The isolation story is not "the api remembers to filter by org_id". It is
//! RLS in the database, keyed on `app.tenant_id`, which nothing but
//! [`tenant_tx`] sets. A query that skips this helper reads zero rows rather
//! than everyone's — a forgotten tenant is an empty page, never a leak.

use sqlx::{PgPool, Postgres, Transaction, postgres::PgPoolOptions};

/// The pool the request path uses — always as `trazium_app`, never as the
/// migration owner. The append-only grant on `events` only means something if
/// nothing else ever connects.
///
/// Lazy on purpose: the process comes up and answers liveness even when
/// Postgres is briefly gone. `/v1/ready` is where the truth about the database
/// is told.
pub fn connect(url: &str) -> PgPool {
    PgPoolOptions::new()
        .max_connections(16)
        .connect_lazy(url)
        .expect("DATABASE_URL must be a valid Postgres connection string")
}

/// Apply `backend/migrations` against an **owner** connection.
///
/// Separate from [`connect`] because the app role cannot CREATE anything, by
/// design. Callers hand in the owner URL; in dev that is compose, in
/// production the deploy step.
pub async fn migrate(owner_url: &str) -> Result<(), sqlx::Error> {
    let pool = PgPool::connect(owner_url).await?;
    sqlx::migrate!("../../migrations").run(&pool).await?;
    pool.close().await;
    Ok(())
}

/// Open a transaction bound to one tenant.
///
/// `set_config(..., true)` is `SET LOCAL`: the setting dies with the
/// transaction, so a pooled connection handed to the next request carries no
/// memory of this one. Every RLS policy compares `org_id` against it.
pub async fn tenant_tx<'a>(
    pool: &'a PgPool,
    tenant_id: &str,
) -> Result<Transaction<'a, Postgres>, sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(tenant_id)
        .execute(&mut *tx)
        .await?;
    Ok(tx)
}
