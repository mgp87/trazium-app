//! Envelope encryption: master key → per-tenant data key → per-value ciphertext.
//!
//! Three levels, and each one exists for a reason a dump makes obvious.
//!
//! A dump of `secrets` gives you ciphertext and nonces. A dump of `secrets` and
//! `tenant_keys` gives you those plus data keys that are themselves encrypted.
//! Neither gives you a customer's API key without the master key, which is not
//! in the database at all — it is in the process environment, or a file the
//! process reads, and in production a KMS hands it over at boot.
//!
//! Per-tenant data keys are what makes the blast radius one customer instead of
//! all of them, and what makes rotating a master key cheap: rewrap a row per
//! tenant, and not one of the value ciphertexts moves.
//!
//! AES-256-GCM throughout. The nonce is stored beside the ciphertext because it
//! is not secret; what matters is that it is never reused with the same key,
//! which is why every seal generates a fresh one rather than counting.

use aes_gcm::{
    Aes256Gcm, Key, Nonce,
    aead::{Aead, AeadCore, KeyInit, OsRng},
};

#[derive(Debug, thiserror::Error)]
pub enum CryptoError {
    /// The deployment has not been given a master key. Fails closed and says
    /// so: a process that invented one would encrypt today's secrets with
    /// something tomorrow's process cannot read.
    #[error("no master key — set TRAZIUM_MASTER_KEY (32 bytes, base64) or TRAZIUM_MASTER_KEY_FILE")]
    NoMasterKey,

    #[error("the master key must be 32 bytes, base64-encoded")]
    BadMasterKey,

    /// Wrong key, tampered ciphertext, or a truncated read. Deliberately one
    /// error: which of the three it was is not something a caller should learn.
    #[error("this value cannot be decrypted with this key")]
    Undecryptable,
}

/// A tenant's data key, in memory and nowhere else.
///
/// Not `Debug` and not `Clone` by derive: a key that can be printed ends up in
/// a log, and one that can be cloned ends up in more places than anyone
/// tracked.
pub struct DataKey([u8; 32]);

impl DataKey {
    /// A new key, for a tenant that has never had one.
    pub fn generate() -> Self {
        let key = Aes256Gcm::generate_key(OsRng);
        let mut bytes = [0u8; 32];
        bytes.copy_from_slice(&key);
        Self(bytes)
    }

    /// Encrypt this key with the master key, for storage.
    pub fn wrap(&self) -> Result<Vec<u8>, CryptoError> {
        seal(&master_key()?, &self.0)
    }

    /// Read a stored key back.
    pub fn unwrap_from(wrapped: &[u8]) -> Result<Self, CryptoError> {
        let plain = open(&master_key()?, wrapped)?;
        let bytes: [u8; 32] = plain.try_into().map_err(|_| CryptoError::Undecryptable)?;
        Ok(Self(bytes))
    }

    /// Encrypt one value. The nonce travels with the ciphertext.
    pub fn seal(&self, plaintext: &[u8]) -> Result<Vec<u8>, CryptoError> {
        seal(&self.0, plaintext)
    }

    pub fn open(&self, sealed: &[u8]) -> Result<Vec<u8>, CryptoError> {
        open(&self.0, sealed)
    }
}

/// The master key, from the environment or from a file.
///
/// A file because that is what a Kubernetes secret, a Docker secret and a
/// systemd credential all look like from inside the process — and because an
/// environment variable is visible in more places than people expect.
fn master_key() -> Result<[u8; 32], CryptoError> {
    let encoded = match std::env::var("TRAZIUM_MASTER_KEY") {
        Ok(value) => value,
        Err(_) => {
            let path =
                std::env::var("TRAZIUM_MASTER_KEY_FILE").map_err(|_| CryptoError::NoMasterKey)?;
            std::fs::read_to_string(path).map_err(|_| CryptoError::NoMasterKey)?
        }
    };

    let bytes = base64_decode(encoded.trim()).ok_or(CryptoError::BadMasterKey)?;
    bytes.try_into().map_err(|_| CryptoError::BadMasterKey)
}

/// Is this process able to encrypt at all? Asked at boot so a deployment
/// missing its key learns at start-up rather than the first time a customer
/// saves a credential.
pub fn master_key_present() -> bool {
    master_key().is_ok()
}

/// `nonce || ciphertext`. One blob to store, one thing to get wrong instead of
/// two columns that can drift apart.
fn seal(key: &[u8; 32], plaintext: &[u8]) -> Result<Vec<u8>, CryptoError> {
    let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(key));
    let nonce = Aes256Gcm::generate_nonce(OsRng);
    let mut out = nonce.to_vec();
    out.extend(
        cipher
            .encrypt(&nonce, plaintext)
            .map_err(|_| CryptoError::Undecryptable)?,
    );
    Ok(out)
}

fn open(key: &[u8; 32], sealed: &[u8]) -> Result<Vec<u8>, CryptoError> {
    if sealed.len() < 12 {
        return Err(CryptoError::Undecryptable);
    }
    let (nonce, ciphertext) = sealed.split_at(12);
    Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(key))
        .decrypt(Nonce::from_slice(nonce), ciphertext)
        .map_err(|_| CryptoError::Undecryptable)
}

/// The last four characters of a secret, which is all a list should ever show.
///
/// Four is what every provider's own console shows, so a customer can match
/// what they see here against what they see there — and four characters of a
/// high-entropy key narrow nothing.
pub fn last_four(value: &str) -> String {
    let tail: String = value
        .chars()
        .rev()
        .take(4)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    format!("…{tail}")
}

fn base64_decode(input: &str) -> Option<Vec<u8>> {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    STANDARD.decode(input).ok()
}

/// A key for something that is not a stored value — signing an approval link,
/// for instance.
///
/// Derived from the master key rather than configured separately: one secret to
/// protect, and a purpose string so two uses of it cannot be swapped for each
/// other. Falls back to a per-process key when no master key is set, which
/// means links stop working across a restart — the right failure for a
/// deployment that has not been configured.
pub fn derived_key(purpose: &[u8]) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(master_key().unwrap_or_else(|_| {
        let mut ephemeral = [0u8; 32];
        aes_gcm::aead::rand_core::RngCore::fill_bytes(&mut OsRng, &mut ephemeral);
        ephemeral
    }));
    hasher.update(purpose);
    hasher.finalize().into()
}

/// A key a deployment can paste into its configuration.
pub fn generate_master_key() -> String {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    let key = Aes256Gcm::generate_key(OsRng);
    STANDARD.encode(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    /* The master key is process-wide state, and these tests change it. Cargo
    runs them on threads of one process, so without this they race and the
    failure looks like a crypto bug rather than a test bug. */
    static ENV: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// Sets a master key for this test, holding the environment until it ends.
    fn with_master_key() -> std::sync::MutexGuard<'static, ()> {
        let guard = ENV.lock().unwrap_or_else(|e| e.into_inner());
        unsafe { std::env::set_var("TRAZIUM_MASTER_KEY", generate_master_key()) };
        guard
    }

    #[test]
    fn a_value_survives_the_round_trip_and_nothing_else_does() {
        let _env = with_master_key();
        let key = DataKey::generate();

        let secret = b"sk-ant-api03-not-a-real-key";
        let sealed = key.seal(secret).expect("seal");
        assert_eq!(key.open(&sealed).expect("open"), secret);

        // The ciphertext does not contain the plaintext, which is the whole
        // point of the dump test upstairs.
        assert!(
            !sealed.windows(secret.len()).any(|w| w == secret),
            "the plaintext must not appear in the ciphertext"
        );

        // Another tenant's key opens nothing.
        assert!(DataKey::generate().open(&sealed).is_err());
    }

    #[test]
    fn the_same_value_seals_differently_every_time() {
        let _env = with_master_key();
        let key = DataKey::generate();
        let once = key.seal(b"same").expect("seal");
        let twice = key.seal(b"same").expect("seal");
        assert_ne!(
            once, twice,
            "a fresh nonce per seal, or equal values would be visibly equal"
        );
    }

    #[test]
    fn a_tampered_value_is_refused_rather_than_returned() {
        let _env = with_master_key();
        let key = DataKey::generate();
        let mut sealed = key.seal(b"sk-live-abcdef").expect("seal");

        let last = sealed.len() - 1;
        sealed[last] ^= 0x01;
        assert!(
            key.open(&sealed).is_err(),
            "GCM authenticates, not just hides"
        );

        assert!(
            key.open(&[]).is_err(),
            "and a truncated blob is not a value"
        );
        assert!(key.open(&[0u8; 8]).is_err());
    }

    #[test]
    fn a_data_key_survives_wrapping() {
        let _env = with_master_key();
        let key = DataKey::generate();
        let sealed = key.seal(b"value").expect("seal");

        let wrapped = key.wrap().expect("wrap");
        let read_back = DataKey::unwrap_from(&wrapped).expect("unwrap");
        assert_eq!(read_back.open(&sealed).expect("open"), b"value");

        // A wrapped key is not a key: without the master key it is noise.
        unsafe { std::env::set_var("TRAZIUM_MASTER_KEY", generate_master_key()) };
        assert!(
            DataKey::unwrap_from(&wrapped).is_err(),
            "rotating the master key without rewrapping must fail loudly"
        );
    }

    #[test]
    fn a_missing_master_key_fails_closed() {
        let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
        unsafe {
            std::env::remove_var("TRAZIUM_MASTER_KEY");
            std::env::remove_var("TRAZIUM_MASTER_KEY_FILE");
        }
        assert!(!master_key_present());
        assert!(matches!(
            DataKey::generate().wrap(),
            Err(CryptoError::NoMasterKey)
        ));

        unsafe { std::env::set_var("TRAZIUM_MASTER_KEY", "obviously not base64 32 bytes") };
        assert!(matches!(
            DataKey::generate().wrap(),
            Err(CryptoError::BadMasterKey)
        ));
    }

    #[test]
    fn a_list_shows_four_characters_and_no_more() {
        assert_eq!(last_four("sk-ant-api03-abcd1234"), "…1234");
        assert_eq!(last_four("ab"), "…ab");
        assert_eq!(last_four(""), "…");
    }
}
