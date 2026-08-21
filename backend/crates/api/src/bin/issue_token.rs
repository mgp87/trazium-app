//! The bootstrap token, and the only one that is not created through `/v1`.
//!
//!   MIGRATE_DATABASE_URL=postgres://trazium:trazium@localhost/trazium \
//!     cargo run -p api --bin issue-token -- <org-slug> [name] [scopes]
//!
//! Every other token is minted by `POST /v1/tokens`, which needs an `admin`
//! token to call — so exactly one has to come from outside the API. This runs
//! as the owner (RLS does not apply) and prints the secret once.

use api::auth::mint;
use sqlx::PgPool;

#[tokio::main]
async fn main() {
    let url = std::env::var("MIGRATE_DATABASE_URL")
        .expect("MIGRATE_DATABASE_URL (owner credentials) must be set");

    let mut args = std::env::args().skip(1);
    let slug = args
        .next()
        .expect("usage: issue-token <org-slug> [name] [scopes]");
    let name = args.next().unwrap_or_else(|| "bootstrap".into());
    let scopes = args.next().unwrap_or_else(|| "admin".into());
    let scopes: Vec<&str> = scopes.split(',').map(str::trim).collect();

    let pool = PgPool::connect(&url).await.expect("connect as owner");
    let org: (uuid::Uuid,) = sqlx::query_as("SELECT id FROM orgs WHERE slug = $1")
        .bind(&slug)
        .fetch_one(&pool)
        .await
        .unwrap_or_else(|e| panic!("no org with slug `{slug}`: {e}"));

    let minted = mint("api");
    sqlx::query(
        "INSERT INTO api_tokens (org_id, name, prefix, token_hash, scopes, created_by)
         VALUES ($1, $2, $3, $4, $5::text[]::token_scope[], 'issue-token')",
    )
    .bind(org.0)
    .bind(&name)
    .bind(&minted.prefix)
    .bind(&minted.hash)
    .bind(&scopes)
    .execute(&pool)
    .await
    .expect("insert token");

    println!("{}", minted.secret);
    eprintln!("^ shown once. Store it now; the database keeps only the hash.");
}
