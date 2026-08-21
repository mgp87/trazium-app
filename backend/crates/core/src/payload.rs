//! Where the bytes live when they are too big for a row.
//!
//! Content addressing does the filing: the key IS the BLAKE3 of the contents,
//! so storing the same payload twice stores it once, and the address in an
//! event is enough to find it. It also makes the read path self-checking —
//! [`PayloadStore::get`] rehashes what it read and refuses to hand back
//! something that is not what was asked for. A blob quietly rewritten in object
//! storage fails here, and fails again in `verify`, because the same hash sits
//! inside the hashed event.
//!
//! Two backends, one code path: an S3-compatible bucket (R2 in production,
//! MinIO in the dev stack) and a directory on disk (self-hosted, air-gapped,
//! and every test that should not need a network).
//!
//! ponytail: an enum, not a trait object. There are exactly two backends and
//! no reason to expect a third; a `dyn PayloadStore` would buy indirection and
//! an async-trait dependency and give nothing back. If a third ever appears,
//! the variants become a trait and every caller keeps compiling.

use std::path::{Path, PathBuf};

use rusty_s3::{Bucket, Credentials, S3Action, UrlStyle};

use crate::canon::hash_bytes;

#[derive(Debug, thiserror::Error)]
pub enum PayloadError {
    #[error("payload {0} not found")]
    NotFound(String),

    /// What came back is not what was asked for. Either the store handed over
    /// the wrong object or the bytes were altered where they lay.
    #[error("payload {expected} read back as {actual} — the stored bytes changed")]
    Corrupt { expected: String, actual: String },

    #[error("payload store i/o: {0}")]
    Io(#[from] std::io::Error),

    #[error("payload store transport: {0}")]
    Http(#[from] reqwest::Error),

    #[error("payload store rejected the request: {status} {body}")]
    Rejected { status: u16, body: String },
}

type Result<T> = std::result::Result<T, PayloadError>;

#[derive(Debug, Clone)]
pub enum PayloadStore {
    Fs(FsStore),
    S3(S3Store),
}

impl PayloadStore {
    /// Store bytes, return their address. Idempotent: the same bytes always
    /// produce the same key, and storing them again is a no-op.
    pub async fn put(&self, bytes: &[u8]) -> Result<String> {
        match self {
            Self::Fs(s) => s.put(bytes).await,
            Self::S3(s) => s.put(bytes).await,
        }
    }

    /// Fetch by address, verifying on the way out.
    pub async fn get(&self, hash: &str) -> Result<Vec<u8>> {
        let bytes = match self {
            Self::Fs(s) => s.get(hash).await,
            Self::S3(s) => s.get(hash).await,
        }?;

        let actual = hash_bytes(&bytes);
        if actual != hash {
            return Err(PayloadError::Corrupt {
                expected: hash.into(),
                actual,
            });
        }
        Ok(bytes)
    }

    /// A URL the caller's own client can follow, valid for `ttl`.
    ///
    /// `None` for the filesystem backend, which has nothing to sign — the api
    /// streams those bytes itself. This is the difference the `/v1/payloads`
    /// route exists to hide.
    pub fn signed_url(&self, hash: &str, ttl: std::time::Duration) -> Option<String> {
        match self {
            Self::Fs(_) => None,
            Self::S3(s) => Some(s.signed_url(hash, ttl)),
        }
    }
}

/// `<hash>` → `ab/cd/<hash>`. One flat directory with a million objects is a
/// directory no filesystem enjoys, and the same layout in a bucket keeps
/// listings navigable.
fn key_for(hash: &str) -> String {
    format!("{}/{}/{}", &hash[0..2], &hash[2..4], hash)
}

/* -------------------------------------------------------------------- fs */

#[derive(Debug, Clone)]
pub struct FsStore {
    root: PathBuf,
}

impl FsStore {
    pub fn new(root: impl AsRef<Path>) -> Self {
        Self {
            root: root.as_ref().to_path_buf(),
        }
    }

    fn path(&self, hash: &str) -> PathBuf {
        self.root.join(key_for(hash))
    }

    async fn put(&self, bytes: &[u8]) -> Result<String> {
        let hash = hash_bytes(bytes);
        let path = self.path(&hash);

        // Already there means already correct: the name is the checksum.
        if tokio::fs::try_exists(&path).await? {
            return Ok(hash);
        }

        if let Some(parent) = path.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        /* Write beside, then rename: a reader must never find a half-written
        payload under a name that promises the whole of it. */
        let staging = path.with_extension("partial");
        tokio::fs::write(&staging, bytes).await?;
        tokio::fs::rename(&staging, &path).await?;
        Ok(hash)
    }

    async fn get(&self, hash: &str) -> Result<Vec<u8>> {
        tokio::fs::read(self.path(hash))
            .await
            .map_err(|e| match e.kind() {
                std::io::ErrorKind::NotFound => PayloadError::NotFound(hash.into()),
                _ => e.into(),
            })
    }
}

/* -------------------------------------------------------------------- s3 */

#[derive(Debug, Clone)]
pub struct S3Store {
    bucket: Bucket,
    credentials: Credentials,
    http: reqwest::Client,
}

/// How long a PUT or GET the api issues itself may take.
const REQUEST_TTL: std::time::Duration = std::time::Duration::from_secs(60);

impl S3Store {
    /// `endpoint` is R2's account URL in production and MinIO's in dev. Path
    /// style, because a MinIO on localhost has no per-bucket DNS and R2
    /// accepts both.
    pub fn new(
        endpoint: &str,
        region: &str,
        bucket: &str,
        access_key: &str,
        secret_key: &str,
    ) -> std::result::Result<Self, url::ParseError> {
        Ok(Self {
            bucket: Bucket::new(
                endpoint.parse()?,
                UrlStyle::Path,
                bucket.to_string(),
                region.to_string(),
            )
            .map_err(|_| url::ParseError::EmptyHost)?,
            credentials: Credentials::new(access_key, secret_key),
            http: reqwest::Client::new(),
        })
    }

    pub fn signed_url(&self, hash: &str, ttl: std::time::Duration) -> String {
        self.bucket
            .get_object(Some(&self.credentials), &key_for(hash))
            .sign(ttl)
            .to_string()
    }

    async fn put(&self, bytes: &[u8]) -> Result<String> {
        let hash = hash_bytes(bytes);
        let url = self
            .bucket
            .put_object(Some(&self.credentials), &key_for(&hash))
            .sign(REQUEST_TTL);

        let res = self.http.put(url).body(bytes.to_vec()).send().await?;
        if !res.status().is_success() {
            return Err(rejected(res).await);
        }
        Ok(hash)
    }

    async fn get(&self, hash: &str) -> Result<Vec<u8>> {
        let res = self
            .http
            .get(self.signed_url(hash, REQUEST_TTL))
            .send()
            .await?;
        if res.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(PayloadError::NotFound(hash.into()));
        }
        if !res.status().is_success() {
            return Err(rejected(res).await);
        }
        Ok(res.bytes().await?.to_vec())
    }
}

async fn rejected(res: reqwest::Response) -> PayloadError {
    let status = res.status().as_u16();
    let body = res.text().await.unwrap_or_default();
    PayloadError::Rejected {
        status,
        // S3 error bodies are XML and can be long; the first line names the code.
        body: body.chars().take(300).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_fans_out_by_its_own_first_bytes() {
        assert_eq!(key_for("abcdef0123"), "ab/cd/abcdef0123");
    }

    #[tokio::test]
    async fn the_filesystem_backend_round_trips_and_deduplicates() {
        let root = std::env::temp_dir().join(format!("trazium-payload-{}", uuid::Uuid::new_v4()));
        let store = PayloadStore::Fs(FsStore::new(&root));

        let hash = store.put(b"the payload").await.expect("put");
        assert_eq!(store.get(&hash).await.expect("get"), b"the payload");

        // Storing the same bytes again is the same address and one object.
        assert_eq!(store.put(b"the payload").await.expect("put"), hash);
        assert_eq!(count_files(&root), 1, "content addressing deduplicates");

        assert!(
            matches!(
                store.get(&"0".repeat(64)).await,
                Err(PayloadError::NotFound(_))
            ),
            "a hash nobody stored is not found"
        );

        // Rewrite the stored bytes under their old name: the read must refuse.
        let path = root.join(key_for(&hash));
        tokio::fs::write(&path, b"something else")
            .await
            .expect("tamper");
        assert!(
            matches!(store.get(&hash).await, Err(PayloadError::Corrupt { .. })),
            "a payload altered where it lies is caught on the way out"
        );

        tokio::fs::remove_dir_all(&root).await.ok();
    }

    fn count_files(root: &Path) -> usize {
        let mut n = 0;
        let mut stack = vec![root.to_path_buf()];
        while let Some(dir) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for e in entries.flatten() {
                if e.path().is_dir() {
                    stack.push(e.path());
                } else {
                    n += 1;
                }
            }
        }
        n
    }
}
