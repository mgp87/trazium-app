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

/// Who is making this request, and by which of the two doors.
///
/// A person signs in with WorkOS and acts with the role their organisation gave
/// them. A machine presents an API key and acts with the scopes that key was
/// minted with. The planes never mix: a key carries no user identity, and a
/// session is never replayed as a key, so the actor in the log is always either
/// a named person or a named key.
#[derive(Debug, Clone)]
pub enum Principal {
    /// A signed-in person.
    User {
        user_id: Uuid,
        org_id: Uuid,
        role: String,
    },
    /// A key, in a pipeline.
    Key {
        token_id: Uuid,
        org_id: Uuid,
        scopes: Vec<Scope>,
    },
}

impl Principal {
    pub fn org_id(&self) -> Uuid {
        match self {
            Self::User { org_id, .. } | Self::Key { org_id, .. } => *org_id,
        }
    }

    /// How the log names whoever did this.
    pub fn actor(&self) -> String {
        match self {
            Self::User { user_id, .. } => format!("user:{user_id}"),
            Self::Key { token_id, .. } => format!("token:{token_id}"),
        }
    }

    pub fn user_id(&self) -> Option<Uuid> {
        match self {
            Self::User { user_id, .. } => Some(*user_id),
            Self::Key { .. } => None,
        }
    }

    /// For a key, the scopes it was minted with — `admin` implying the rest,
    /// since it is the one a person delegates rather than a pipeline needs. For
    /// a person, what their role allows.
    pub fn require(&self, scope: Scope) -> ApiResult<()> {
        let allowed = match self {
            Self::Key { scopes, .. } => scopes.contains(&scope) || scopes.contains(&Scope::Admin),
            Self::User { role, .. } => crate::workos::role_allows(role, scope),
        };
        if allowed {
            return Ok(());
        }
        Err(ApiError::Forbidden {
            scope: scope.as_str(),
        })
    }
}

/// A person, and only a person.
///
/// Endpoints that take this are refused to API keys outright, whatever scopes
/// the key holds — key management above all. A leaked CI token that could mint
/// an admin key is not a leaked token, it is a compromised organisation.
#[derive(Debug, Clone)]
pub struct Session {
    pub user_id: Uuid,
    pub org_id: Uuid,
    pub role: String,
}

impl Session {
    pub fn require(&self, scope: Scope) -> ApiResult<()> {
        if crate::workos::role_allows(&self.role, scope) {
            return Ok(());
        }
        Err(ApiError::Forbidden {
            scope: scope.as_str(),
        })
    }

    pub fn actor(&self) -> String {
        format!("user:{}", self.user_id)
    }
}

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    /// What this process has done since it started. Aggregate only.
    pub metrics: crate::observe::Shared,
    /// Per credential, once one is known.
    pub limits: Arc<RateLimiter>,
    /// Per address, before one is. See `guard::throttle`.
    pub sources: Arc<RateLimiter>,
    pub payloads: Arc<trazium_core::payload::PayloadStore>,
    pub workos: crate::workos::Workos,
}

impl FromRef<AppState> for PgPool {
    fn from_ref(state: &AppState) -> Self {
        state.pool.clone()
    }
}

impl FromRef<AppState> for crate::observe::Shared {
    fn from_ref(state: &AppState) -> Self {
        state.metrics.clone()
    }
}

impl FromRef<AppState> for Arc<trazium_core::payload::PayloadStore> {
    fn from_ref(state: &AppState) -> Self {
        state.payloads.clone()
    }
}

fn bearer(parts: &Parts) -> ApiResult<&str> {
    parts
        .headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .ok_or(ApiError::Unauthenticated)
}

impl FromRequestParts<AppState> for Principal {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let presented = bearer(parts)?;

        /* The prefix decides which plane, and there is no falling back to the
        other one. A request's identity must not depend on which attempt
        happened to succeed. */
        if crate::workos::looks_like_api_key(presented) {
            let key = authenticate(&state.pool, presented).await?;
            let Principal::Key { token_id, .. } = &key else {
                unreachable!("authenticate returns a key")
            };
            state.limits.check(*token_id)?;
            /* The first moment anybody knows whose request this is. Everything
            reported from here on carries it. */
            crate::observe::name_tenant(key.org_id(), &key.actor());
            return Ok(key);
        }

        let session = authenticate_session(state, presented).await?;
        // Sessions are rate limited per user, on the same coarse window.
        state.limits.check(session.user_id)?;
        crate::observe::name_tenant(session.org_id, &format!("user:{}", session.user_id));
        Ok(Principal::User {
            user_id: session.user_id,
            org_id: session.org_id,
            role: session.role,
        })
    }
}

/// `Option<Principal>`: present when a credential was presented and accepted,
/// absent when none was.
///
/// For the one endpoint that also takes a signed link — an approval decided
/// from an email, where there is no session to have. A credential that was
/// presented and *rejected* is still a rejection: this is not a way to
/// downgrade a bad token into anonymity.
impl axum::extract::OptionalFromRequestParts<AppState> for Principal {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Option<Self>, Self::Rejection> {
        if bearer(parts).is_err() {
            return Ok(None);
        }
        <Self as FromRequestParts<AppState>>::from_request_parts(parts, state)
            .await
            .map(Some)
    }
}

impl FromRequestParts<AppState> for Session {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let presented = bearer(parts)?;
        if crate::workos::looks_like_api_key(presented) {
            /* Deliberately explicit. This is the one refusal a customer will
            hit and wonder about, and "your key is fine, it just cannot do
            this" saves them an hour of thinking it is broken. */
            return Err(ApiError::KeyPlane);
        }
        let session = authenticate_session(state, presented).await?;
        state.limits.check(session.user_id)?;
        Ok(session)
    }
}

async fn authenticate_session(state: &AppState, presented: &str) -> ApiResult<Session> {
    if !state.workos.configured() {
        return Err(ApiError::Unauthenticated);
    }
    let claims = state.workos.verify(presented).await?;
    let org = claims.org_id.clone().ok_or(ApiError::NoOrganisation)?;

    let row: Option<(Uuid, Uuid, String)> = sqlx::query_as(
        "SELECT out_user_id, out_org_id, out_role::text
         FROM app_principal_from_workos($1, $2, $3, $4, $5)",
    )
    .bind(&claims.sub)
    .bind(&org)
    .bind(claims.email())
    .bind(claims.name())
    .bind(claims.role.clone().unwrap_or_default())
    .fetch_optional(&state.pool)
    .await?;

    let (user_id, org_id, role) = row.ok_or(ApiError::Unauthenticated)?;
    Ok(Session {
        user_id,
        org_id,
        role,
    })
}

/// `trz_api_9f3a_<secret>` → `trz_api_9f3a`.
fn prefix_of(token: &str) -> Option<&str> {
    let mut at = 0;
    for _ in 0..3 {
        at += token[at..].find('_')? + 1;
    }
    Some(&token[..at - 1])
}

pub async fn authenticate(pool: &PgPool, presented: &str) -> ApiResult<Principal> {
    let prefix = prefix_of(presented).ok_or(ApiError::Unauthenticated)?;

    let candidates: Vec<(Uuid, Uuid, String, Vec<Scope>)> =
        sqlx::query_as("SELECT id, org_id, token_hash, scopes FROM app_token_by_prefix($1)")
            .bind(prefix)
            .fetch_all(pool)
            .await?;

    for (token_id, org_id, hash, scopes) in candidates {
        let Ok(parsed) = PasswordHash::new(&hash) else {
            tracing::warn!("token {token_id} has an unreadable hash — ignoring it");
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

            return Ok(Principal::Key {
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
    windows: Mutex<HashMap<u64, (u64, u32)>>,
}

impl RateLimiter {
    pub fn per_minute(per_minute: u32) -> Self {
        Self {
            per_minute,
            windows: Mutex::new(HashMap::new()),
        }
    }

    /// Whoever is asking, before anyone knows who that is.
    ///
    /// The window is keyed by address rather than by credential, which is the
    /// only key available to a request that has not authenticated yet — and
    /// the one that matters, because verifying a token costs an argon2 hash on
    /// purpose. Without this, anybody at all can make this process do that
    /// work as fast as they can send bytes.
    ///
    /// A hash rather than the address itself: the map is a bounded thing that
    /// holds two minutes of traffic, and a collision merges two strangers'
    /// budgets rather than leaking anything between them.
    pub fn check_source(&self, source: &str) -> ApiResult<()> {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        std::hash::Hash::hash(source, &mut hasher);
        self.check_key(std::hash::Hasher::finish(&hasher))
    }

    pub fn check(&self, token_id: Uuid) -> ApiResult<()> {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        std::hash::Hash::hash(&token_id, &mut hasher);
        self.check_key(std::hash::Hasher::finish(&hasher))
    }

    fn check_key(&self, key: u64) -> ApiResult<()> {
        let minute = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("the clock is after 1970")
            .as_secs()
            / 60;

        let mut windows = self.windows.lock().expect("rate limiter mutex");
        // The map only ever holds callers seen this minute and the last one.
        windows.retain(|_, (w, _)| *w + 1 >= minute);

        let entry = windows.entry(key).or_insert((minute, 0));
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

    fn key(scopes: Vec<Scope>) -> Principal {
        Principal::Key {
            token_id: Uuid::nil(),
            org_id: Uuid::nil(),
            scopes,
        }
    }

    #[test]
    fn a_key_carries_its_scopes_and_admin_implies_the_rest() {
        assert!(key(vec![Scope::Admin]).require(Scope::Deploy).is_ok());

        let reader = key(vec![Scope::Read]);
        assert!(reader.require(Scope::Read).is_ok());
        assert!(reader.require(Scope::Write).is_err());
        assert!(reader.require(Scope::Admin).is_err());
    }

    #[test]
    fn a_person_carries_a_role_and_a_key_carries_no_person() {
        let person = Principal::User {
            user_id: Uuid::from_u128(7),
            org_id: Uuid::nil(),
            role: "developer".into(),
        };
        assert!(person.require(Scope::Write).is_ok());
        assert!(
            person.require(Scope::Admin).is_err(),
            "a developer does not mint keys"
        );
        assert_eq!(person.actor(), format!("user:{}", Uuid::from_u128(7)));
        assert_eq!(person.user_id(), Some(Uuid::from_u128(7)));

        let machine = key(vec![Scope::Admin]);
        assert_eq!(
            machine.user_id(),
            None,
            "a key is never a person, whatever it may do"
        );
        assert!(machine.actor().starts_with("token:"));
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

        /* Rewind this token's window: the limit is per window, not for all
        time. The map is keyed by the hash of whoever is asking, so the test
        reaches for it the same way the limiter does. */
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        std::hash::Hash::hash(&id, &mut hasher);
        let key = std::hash::Hasher::finish(&hasher);
        limiter
            .windows
            .lock()
            .unwrap()
            .insert(key, (u64::MAX / 2, 99));
        assert!(limiter.check(id).is_ok());
    }

    /// The budget a stranger gets, which is keyed by address rather than by a
    /// credential nobody has presented yet.
    #[test]
    fn an_address_has_its_own_window() {
        let limiter = RateLimiter::per_minute(2);
        assert!(limiter.check_source("203.0.113.7").is_ok());
        assert!(limiter.check_source("203.0.113.7").is_ok());
        assert!(
            limiter.check_source("203.0.113.7").is_err(),
            "the third request from one place is refused before it costs an \
             argon2 hash"
        );

        // Somebody else is somebody else.
        assert!(limiter.check_source("203.0.113.8").is_ok());
    }
}
