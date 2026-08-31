//! The session plane: a person, authenticated by WorkOS.
//!
//! The app sends the AuthKit access token; this verifies it against WorkOS's
//! published signing keys and turns it into a tenant and a role. Verification
//! is local — one JWKS fetch, cached — so a signed-in customer's every request
//! does not become a request to somebody else's API.
//!
//! What is trusted from the token: that WorkOS signed it, that it has not
//! expired, and who it says the user and organisation are. What is *not*
//! trusted: the role. WorkOS's `role` claim seeds a membership the first time a
//! person appears and is ignored afterwards, because once a membership exists
//! this schema is authoritative about what it may do — otherwise anyone who
//! could influence a claim could promote themselves.

use std::{
    sync::{Arc, RwLock},
    time::{Duration, Instant},
};

use jsonwebtoken::{Algorithm, DecodingKey, Validation, jwk::JwkSet};
use serde::Deserialize;

use crate::error::ApiError;

/// Claims AuthKit puts in an access token. Everything except `sub` and `exp` is
/// optional, because which of them WorkOS includes depends on how the customer
/// configured their environment, and a missing optional claim must degrade
/// rather than lock somebody out.
#[derive(Debug, Deserialize)]
pub struct Claims {
    pub sub: String,
    pub org_id: Option<String>,
    pub role: Option<String>,
    pub email: Option<String>,
    #[serde(rename = "first_name")]
    pub first_name: Option<String>,
    #[serde(rename = "last_name")]
    pub last_name: Option<String>,
}

impl Claims {
    /// A display name, from whatever the token happened to carry.
    pub fn name(&self) -> String {
        match (&self.first_name, &self.last_name) {
            (Some(f), Some(l)) => format!("{f} {l}"),
            (Some(one), None) | (None, Some(one)) => one.clone(),
            (None, None) => self.email.clone().unwrap_or_default(),
        }
    }

    /// `users.email` is NOT NULL and unique, and an access token need not carry
    /// one. A stable placeholder derived from the WorkOS user id keeps
    /// provisioning working and is obviously a placeholder to anyone reading
    /// the members list.
    ///
    /// ponytail: the real fix is one call to WorkOS's user endpoint the first
    /// time a person appears, which needs an API key this process does not have
    /// yet. Worth doing when the members screen exists (F-050 settings).
    pub fn email(&self) -> String {
        self.email
            .clone()
            .unwrap_or_else(|| format!("{}@users.workos.com", self.sub))
    }
}

/// Verifies access tokens against WorkOS's published keys.
#[derive(Clone)]
pub struct Workos {
    jwks_url: Option<String>,
    http: reqwest::Client,
    keys: Arc<RwLock<Option<(JwkSet, Instant)>>>,
}

/// WorkOS rotates signing keys rarely, and an unknown `kid` refetches
/// immediately regardless — so this is about not making a network call per
/// request, not about staying current.
const JWKS_TTL: Duration = Duration::from_secs(600);

impl Workos {
    /// From the environment. `WORKOS_CLIENT_ID` is all a deployment needs;
    /// `WORKOS_JWKS_URL` exists so a test can point at its own key set.
    ///
    /// With neither set the session plane is simply off, and every request that
    /// presents a session token is refused. A deployment that forgot to
    /// configure WorkOS should fail closed and say so, not fall through to some
    /// other way of deciding who somebody is.
    pub fn from_env() -> Self {
        let client_id = std::env::var("WORKOS_CLIENT_ID").ok();
        let jwks_url = std::env::var("WORKOS_JWKS_URL").ok().or_else(|| {
            client_id
                .as_ref()
                .map(|id| format!("https://api.workos.com/sso/jwks/{id}"))
        });

        /* A JWKS without the client id is the dangerous half of a
        configuration. The issuer is pinned from the client id, so with keys
        and no id this would accept anything that JWKS ever signed — including
        a token minted for a different application that happens to share it.
        Refusing to start is the only safe reading: a session plane nobody
        meant to weaken is worse than one that is plainly off. */
        assert!(
            !(jwks_url.is_some() && client_id.is_none()),
            "WORKOS_JWKS_URL is set without WORKOS_CLIENT_ID. The issuer is \
             pinned from the client id, so this configuration would accept any \
             token those keys ever signed. Set WORKOS_CLIENT_ID, or unset both \
             to run on API keys alone."
        );

        if jwks_url.is_none() {
            tracing::warn!(
                "WORKOS_CLIENT_ID unset — the session plane is off; API keys still work"
            );
        }
        Self {
            jwks_url,
            http: reqwest::Client::new(),
            keys: Arc::new(RwLock::new(None)),
        }
    }

    pub fn configured(&self) -> bool {
        self.jwks_url.is_some()
    }

    async fn jwks(&self, force: bool) -> Result<JwkSet, ApiError> {
        if !force
            && let Some((set, fetched)) = self.keys.read().expect("jwks lock").as_ref()
            && fetched.elapsed() < JWKS_TTL
        {
            return Ok(set.clone());
        }

        let url = self.jwks_url.as_ref().ok_or(ApiError::Unauthenticated)?;
        let set: JwkSet = self
            .http
            .get(url)
            .send()
            .await
            .map_err(|e| {
                tracing::warn!("fetching {url}: {e}");
                ApiError::Unauthenticated
            })?
            .json()
            .await
            .map_err(|e| {
                tracing::warn!("reading the key set from {url}: {e}");
                ApiError::Unauthenticated
            })?;

        *self.keys.write().expect("jwks lock") = Some((set.clone(), Instant::now()));
        Ok(set)
    }

    /// Verify a token and return its claims. Every failure is the same 401: a
    /// caller learning *why* their forged token was refused learns how to forge
    /// a better one.
    pub async fn verify(&self, token: &str) -> Result<Claims, ApiError> {
        let header = jsonwebtoken::decode_header(token).map_err(|_| ApiError::Unauthenticated)?;
        let kid = header.kid.ok_or(ApiError::Unauthenticated)?;

        let mut set = self.jwks(false).await?;
        if set.find(&kid).is_none() {
            // An unknown key is the signal that WorkOS rotated. Refetch once.
            set = self.jwks(true).await?;
        }
        let jwk = set.find(&kid).ok_or(ApiError::Unauthenticated)?;
        let key = DecodingKey::from_jwk(jwk).map_err(|_| ApiError::Unauthenticated)?;

        let mut validation = Validation::new(Algorithm::RS256);
        /* WorkOS issues these for the app, not for this api, so there is no
        audience to check. Expiry and signature are the whole contract, and
        `validate_aud` defaults to true — which would reject every real
        token. */
        validation.validate_aud = false;
        /* Thirty seconds of clock skew, not the library's default minute. An
        access token is short-lived and the app refreshes it; tolerating a
        long-dead one to be kind to a badly-set clock is the wrong trade. */
        validation.leeway = 30;
        /* Pinned, always. `from_env` refuses to start without the client id
        when the session plane is on, so reaching here without one means the
        plane is off and no token can be presented anyway. */
        if let Ok(client_id) = std::env::var("WORKOS_CLIENT_ID") {
            validation.set_issuer(&[format!(
                "https://api.workos.com/user_management/{client_id}"
            )]);
            validation.set_required_spec_claims(&["exp", "iss"]);
        } else {
            return Err(ApiError::Unauthenticated);
        }

        jsonwebtoken::decode::<Claims>(token, &key, &validation)
            .map(|data| data.claims)
            .map_err(|e| {
                tracing::warn!("session token refused: {e}");
                ApiError::Unauthenticated
            })
    }
}

/// Which plane a credential belongs to.
///
/// The prefix decides, and there is no fallback between them: a `trz_` string
/// that fails is refused as an API key and never retried as a session, and a
/// session token that fails is never retried as a key. Trying both would mean a
/// request whose identity depends on which attempt happened to succeed.
pub fn looks_like_api_key(presented: &str) -> bool {
    presented.starts_with("trz_")
}

/// The map from an organisation role to what it may do.
///
/// Deliberately coarse until F-130: `auditor` reads, `developer` also writes
/// and deploys, `admin` and `owner` also administer. The one thing this decides
/// today that matters is who can mint an API key.
pub fn role_allows(role: &str, scope: crate::auth::Scope) -> bool {
    use crate::auth::Scope::*;
    match role {
        "owner" | "admin" => true,
        "developer" => matches!(scope, Read | Write | Deploy),
        "auditor" => matches!(scope, Read),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::Scope;

    #[test]
    fn the_prefix_decides_the_plane() {
        assert!(looks_like_api_key("trz_api_9f3a_deadbeef"));
        assert!(!looks_like_api_key("eyJhbGciOiJSUzI1NiIsImtpZCI6In0.e30.x"));
        assert!(!looks_like_api_key(""));
    }

    #[test]
    fn roles_answer_for_what_they_may_do() {
        for scope in [Scope::Read, Scope::Write, Scope::Deploy, Scope::Admin] {
            assert!(role_allows("owner", scope));
        }
        assert!(role_allows("developer", Scope::Deploy));
        assert!(
            !role_allows("developer", Scope::Admin),
            "minting keys is not a developer's action"
        );
        assert!(role_allows("auditor", Scope::Read));
        assert!(
            !role_allows("auditor", Scope::Write),
            "an auditor reads the record and does not write to it"
        );
        assert!(
            !role_allows("invented", Scope::Read),
            "a role this schema does not know can do nothing"
        );
    }

    #[test]
    fn a_missing_email_claim_still_provisions() {
        let claims = Claims {
            sub: "user_01H".into(),
            org_id: Some("org_01H".into()),
            role: None,
            email: None,
            first_name: None,
            last_name: None,
        };
        assert_eq!(claims.email(), "user_01H@users.workos.com");
        assert_eq!(claims.name(), "");

        let named = Claims {
            first_name: Some("Ada".into()),
            last_name: Some("Lovelace".into()),
            email: Some("ada@example.test".into()),
            ..claims
        };
        assert_eq!(named.name(), "Ada Lovelace");
        assert_eq!(named.email(), "ada@example.test");
    }
}
