//! What the schema promises, checked against a real Postgres.
//!
//! Two promises, and neither is a code convention:
//!   1. A tenant sees its own rows and nothing else, enforced by RLS below the
//!      application — an application bug is not a data breach.
//!   2. `events` is append-only, enforced by grant — there is no privileged
//!      path around the record, not even for the api itself.
//!
//! Both are asserted through the app role (`trazium_app`), the one the api
//! actually connects as. Seeding runs as the migration owner, which in CI is a
//! superuser and therefore bypasses RLS — that asymmetry IS the test.
//!
//! Skipped when TEST_DATABASE_URL is unset, so `cargo test` on a laptop with
//! no database still passes. CI always sets it (see .github/workflows/ci.yml),
//! so the promises are checked on every push.

use api::db;
use sqlx::PgPool;

/// Dropped and recreated on every run: "idempotent from zero" means nothing
/// if the test starts from a database someone already migrated.
const TEST_DB: &str = "trazium_rls_test";

#[tokio::test]
async fn schema_isolates_tenants_and_keeps_the_chain_append_only() {
    let Ok(admin_url) = std::env::var("TEST_DATABASE_URL") else {
        eprintln!("TEST_DATABASE_URL unset — skipping the database tests");
        return;
    };

    // postgres://user:pass@host:port/maintenance_db → the same server, our
    // scratch database, once as the owner and once as the app role.
    let (authority, _) = admin_url.rsplit_once('/').expect("url with a database");
    let host = authority
        .rsplit_once('@')
        .map(|(_, h)| h)
        .unwrap_or_else(|| authority.trim_start_matches("postgres://"));
    let owner_url = format!("{authority}/{TEST_DB}");
    let app_url = format!("postgres://trazium_app:trazium_app@{host}/{TEST_DB}");

    // ---------------------------------------------------------- from zero
    let admin = PgPool::connect(&admin_url).await.expect("connect admin");
    sqlx::query(&format!("DROP DATABASE IF EXISTS {TEST_DB} WITH (FORCE)"))
        .execute(&admin)
        .await
        .expect("drop");
    sqlx::query(&format!("CREATE DATABASE {TEST_DB}"))
        .execute(&admin)
        .await
        .expect("create");
    admin.close().await;

    db::migrate(&owner_url).await.expect("migrations from zero");
    // Twice: the second run must be a no-op, not a pile of "already exists".
    db::migrate(&owner_url)
        .await
        .expect("migrations are idempotent");

    let owner = PgPool::connect(&owner_url).await.expect("connect owner");
    let applied: i64 = sqlx::query_scalar("SELECT count(*) FROM _sqlx_migrations")
        .fetch_one(&owner)
        .await
        .expect("migration ledger");
    let on_disk = std::fs::read_dir("../../migrations")
        .expect("migrations dir")
        .filter(|e| {
            e.as_ref()
                .is_ok_and(|e| e.path().extension().is_some_and(|x| x == "sql"))
        })
        .count() as i64;
    assert_eq!(
        applied, on_disk,
        "every migration file applied exactly once"
    );

    // ------------------------------------------------------------- seeding
    let org_a = seed_org(&owner, "Tenant A", "tenant-a").await;
    let org_b = seed_org(&owner, "Tenant B", "tenant-b").await;
    owner.close().await;

    // ----------------------------------------------------- the app's view
    let app = db::connect(&app_url);

    let mut tx = db::tenant_tx(&app, &org_a).await.expect("tenant tx");
    for table in ["orgs", "api_tokens", "events"] {
        let visible: i64 = sqlx::query_scalar(&format!("SELECT count(*) FROM {table}"))
            .fetch_one(&mut *tx)
            .await
            .unwrap_or_else(|e| panic!("count {table}: {e}"));
        assert_eq!(visible, 1, "tenant A sees exactly its own row in {table}");
    }
    // The explicit ask of the DoD: a valid session reaching for another
    // tenant's rows gets no error and no rows — the safest possible answer.
    let theirs: i64 = sqlx::query_scalar("SELECT count(*) FROM api_tokens WHERE org_id = $1::uuid")
        .bind(&org_b)
        .fetch_one(&mut *tx)
        .await
        .expect("cross-tenant select");
    assert_eq!(theirs, 0, "tenant A must not read tenant B");

    // Writing into another tenant is refused by WITH CHECK, not silently
    // dropped.
    let smuggled = sqlx::query(
        "INSERT INTO api_tokens (org_id, name, prefix, token_hash, scopes, created_by)
         VALUES ($1::uuid, 'smuggled', 'trz_x', 'x', ARRAY['admin']::token_scope[], 'attacker')",
    )
    .bind(&org_b)
    .execute(&mut *tx)
    .await;
    assert!(smuggled.is_err(), "writing into tenant B must be refused");
    drop(tx);

    // No tenant set at all — a connection that forgot reads nothing rather
    // than everything. This is why the policies compare against a setting
    // instead of trusting a WHERE clause the api might forget.
    for table in ["orgs", "api_tokens", "events"] {
        let visible: i64 = sqlx::query_scalar(&format!("SELECT count(*) FROM {table}"))
            .fetch_one(&app)
            .await
            .unwrap_or_else(|e| panic!("count {table}: {e}"));
        assert_eq!(visible, 0, "no tenant set must read nothing from {table}");
    }

    // ------------------------------------------------------- append-only
    for table in ["events", "definitions", "verifications"] {
        for statement in [
            format!("UPDATE {table} SET org_id = org_id"),
            format!("DELETE FROM {table}"),
        ] {
            let err = sqlx::query(&statement)
                .execute(&app)
                .await
                .expect_err(&format!("{statement} must be denied"));
            assert!(
                err.to_string().contains("permission denied"),
                "{statement} must fail on grants, not on rows: {err}"
            );
        }
    }
}

/// One org with one API token and one event, inserted as the owner (superuser
/// in CI, so RLS is bypassed). Returns the org id.
async fn seed_org(owner: &PgPool, name: &str, slug: &str) -> String {
    let id: String =
        sqlx::query_scalar("INSERT INTO orgs (name, slug) VALUES ($1, $2) RETURNING id::text")
            .bind(name)
            .bind(slug)
            .fetch_one(owner)
            .await
            .expect("insert org");

    sqlx::query(
        "INSERT INTO api_tokens (org_id, name, prefix, token_hash, scopes, created_by)
         VALUES ($1::uuid, 'ci', 'trz_ci', 'argon2', ARRAY['read']::token_scope[], 'seed')",
    )
    .bind(&id)
    .execute(owner)
    .await
    .expect("insert token");

    sqlx::query(
        "INSERT INTO events
           (org_id, run_id, seq, event_type, actor, payload_hash, prev_hash, event_hash)
         VALUES ($1::uuid, gen_random_uuid(), 1, 'run.started', 'seed', 'ph', '', 'eh')",
    )
    .bind(&id)
    .execute(owner)
    .await
    .expect("insert event");

    id
}
