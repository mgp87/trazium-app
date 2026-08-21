//! Bearer tokens: what a request is allowed to be, before it is allowed to do
//! anything.
//!
//! The shape of a token is `trz_<kind>_<prefix>_<secret>`. Only the prefix is
//! stored in the clear; the whole string is verified against an argon2 hash.
//! Lookup is by prefix — indexed, and the prefix authenticates nothing on its
//! own — then the secret has to survive the verify.
//!
//! Liveness is not cached: `app_token_by_prefix` returns only tokens that are
//! neither revoked nor expired, and it runs on every request, so a revoked
//! token stops working on the next call rather than at the end of some TTL.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

use argon2::{
    Argon2, PasswordHash, PasswordHasher, PasswordVerifier,
    password_hash::{
        SaltString,
        rand_core::{OsRng, RngCore},
    },
};
use axum::{
    extract::{FromRef, FromRequestParts},
    http::request::Parts,
};
use sqlx::PgPool;
use uuid::Uuid;

use crate::error::{ApiError, ApiResult};

#[derive(Debug, Clone, Copy, PartialEq, Eq, sqlx::Type, serde::Serialize, serde::Deserialize)]
#[sqlx(type_name = "token_scope", rename_all = "lowercase")]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    Read,
    Write,
    Deploy,
    Admin,
    /// Reserved for external runtimes (F-116). No endpoint accepts it yet.
    Ingest,
}

impl Scope {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Write => "write",
            Self::Deploy => "deploy",
            Self::Admin => "admin",
            Self::Ingest => "ingest",
        }
    }
}

/// What the presented token turned out to be. Handlers take this by extractor,
/// so a route that forgets to ask for it simply has no tenant to query with —
/// and RLS gives it nothing.
#[derive(Debug, Clone)]
pub struct Auth {
    pub token_id: Uuid,
    pub org_id: Uuid,
    pub scopes: Vec<Scope>,
}

impl Auth {
    /// `admin` is the only scope that implies the others: it is the one a
    /// person holds, the rest are what a pipeline holds.
    pub fn require(&self, scope: Scope) -> ApiResult<()> {
        if self.scopes.contains(&scope) || self.scopes.contains(&Scope::Admin) {
            return Ok(());
        }
        Err(ApiError::Forbidden {
            scope: scope.as_str(),
        })
    }
}

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub limits: Arc<RateLimiter>,
    pub payloads: Arc<trazium_core::payload::PayloadStore>,
}

impl FromRef<AppState> for PgPool {
    fn from_ref(state: &AppState) -> Self {
        state.pool.clone()
    }
}

impl FromRef<AppState> for Arc<trazium_core::payload::PayloadStore> {
    fn from_ref(state: &AppState) -> Self {
        state.payloads.clone()
    }
}

impl FromRequestParts<AppState> for Auth {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let presented = parts
            .headers
            .get(axum::http::header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .ok_or(ApiError::Unauthenticated)?;

        let auth = authenticate(&state.pool, presented).await?;
        state.limits.check(auth.token_id)?;
        Ok(auth)
    }
}

/// `trz_api_9f3a_<secret>` → `trz_api_9f3a`.
fn prefix_of(token: &str) -> Option<&str> {
    let mut at = 0;
    for _ in 0..3 {
        at += token[at..].find('_')? + 1;
    }
    Some(&token[..at - 1])
}

pub async fn authenticate(pool: &PgPool, presented: &str) -> ApiResult<Auth> {
    let prefix = prefix_of(presented).ok_or(ApiError::Unauthenticated)?;

    let candidates: Vec<(Uuid, Uuid, String, Vec<Scope>)> =
        sqlx::query_as("SELECT id, org_id, token_hash, scopes FROM app_token_by_prefix($1)")
            .bind(prefix)
            .fetch_all(pool)
            .await?;

    for (token_id, org_id, hash, scopes) in candidates {
        let Ok(parsed) = PasswordHash::new(&hash) else {
            eprintln!("token {token_id} has an unreadable hash — ignoring it");
            continue;
        };
        if Argon2::default()
            .verify_password(presented.as_bytes(), &parsed)
            .is_ok()
        {
            /* Best effort, and deliberately outside any transaction the
            handler will open: "when was this token last used" is worth
            nothing if failing to record it can fail the request. */
            let _ = sqlx::query("SELECT app_touch_token($1)")
                .bind(token_id)
                .execute(pool)
                .await;

            return Ok(Auth {
                token_id,
                org_id,
                scopes,
            });
        }
    }

    Err(ApiError::Unauthenticated)
}

/// A freshly minted token: the secret exists exactly here and in the response
/// that carries it out. What is stored is the argon2 hash.
pub struct MintedToken {
    pub secret: String,
    pub prefix: String,
    pub hash: String,
}

pub fn mint(kind: &str) -> MintedToken {
    let mut bytes = [0u8; 24];
    OsRng.fill_bytes(&mut bytes);
    let body: String = bytes.iter().map(|b| format!("{b:02x}")).collect();

    let prefix = format!("trz_{kind}_{}", &body[..4]);
    let secret = format!("{prefix}_{}", &body[4..]);

    let salt = SaltString::generate(&mut OsRng);
    let hash = Argon2::default()
        .hash_password(secret.as_bytes(), &salt)
        .expect("argon2 hashes any input")
        .to_string();

    MintedToken {
        secret,
        prefix,
        hash,
    }
}

/* ------------------------------------------------------------ rate limit */

/// A fixed window per token. Coarse on purpose: the job is to stop a runaway
/// script from turning into a bill, not to shape traffic.
///
/// ponytail: per process. The moment the api runs on more than one replica
/// this becomes per-replica-times-N — that is when it moves to the valkey the
/// dev stack already runs.
pub struct RateLimiter {
    per_minute: u32,
    windows: Mutex<HashMap<Uuid, (u64, u32)>>,
}

impl RateLimiter {
    pub fn per_minute(per_minute: u32) -> Self {
        Self {
            per_minute,
            windows: Mutex::new(HashMap::new()),
        }
    }

    pub fn check(&self, token_id: Uuid) -> ApiResult<()> {
        let minute = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("the clock is after 1970")
            .as_secs()
            / 60;

        let mut windows = self.windows.lock().expect("rate limiter mutex");
        // The map only ever holds tokens seen this minute and the last one.
        windows.retain(|_, (w, _)| *w + 1 >= minute);

        let entry = windows.entry(token_id).or_insert((minute, 0));
        if entry.0 != minute {
            *entry = (minute, 0);
        }
        entry.1 += 1;

        if entry.1 > self.per_minute {
            return Err(ApiError::RateLimited);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_prefix_is_the_first_three_segments() {
        assert_eq!(prefix_of("trz_api_9f3a_deadbeef"), Some("trz_api_9f3a"));
        assert_eq!(
            prefix_of("trz_api_9f3a"),
            None,
            "a bare prefix is not a token"
        );
        assert_eq!(prefix_of("nonsense"), None);
    }

    #[test]
    fn a_minted_token_carries_its_own_prefix_and_verifies() {
        let t = mint("api");
        assert_eq!(prefix_of(&t.secret), Some(t.prefix.as_str()));
        assert!(
            t.secret.len() > t.prefix.len() + 8,
            "the secret is the long part"
        );

        let parsed = PasswordHash::new(&t.hash).expect("a hash we just wrote");
        assert!(
            Argon2::default()
                .verify_password(t.secret.as_bytes(), &parsed)
                .is_ok()
        );
        assert!(
            Argon2::default()
                .verify_password(b"trz_api_9f3a_wrong", &parsed)
                .is_err()
        );

        assert_ne!(mint("api").secret, mint("api").secret, "two mints differ");
    }

    #[test]
    fn admin_implies_every_other_scope() {
        let admin = Auth {
            token_id: Uuid::nil(),
            org_id: Uuid::nil(),
            scopes: vec![Scope::Admin],
        };
        assert!(admin.require(Scope::Deploy).is_ok());

        let reader = Auth {
            scopes: vec![Scope::Read],
            ..admin.clone()
        };
        assert!(reader.require(Scope::Read).is_ok());
        assert!(reader.require(Scope::Write).is_err());
        assert!(reader.require(Scope::Admin).is_err());
    }

    #[test]
    fn the_window_refuses_past_the_limit_and_reopens() {
        let limiter = RateLimiter::per_minute(2);
        let id = Uuid::new_v4();
        assert!(limiter.check(id).is_ok());
        assert!(limiter.check(id).is_ok());
        assert!(
            limiter.check(id).is_err(),
            "the third call in a window is refused"
        );

        // A different token has its own window.
        assert!(limiter.check(Uuid::new_v4()).is_ok());

        // Rewind this token's window by a minute: the limit is per window, not
        // for all time.
        limiter
            .windows
            .lock()
            .unwrap()
            .insert(id, (u64::MAX / 2, 99));
        assert!(limiter.check(id).is_ok());
    }
}
