//! One test body, both backends.
//!
//! The point of the store is that cloud and self-hosted run the same code, so
//! the filesystem and the bucket are asserted against the same expectations
//! rather than against two hand-tuned ones. The S3 half runs whenever
//! TEST_S3_ENDPOINT is set — the dev stack's MinIO, and the same service in CI.

use trazium_core::payload::{FsStore, PayloadError, PayloadStore, S3Store};

/// Above the 5 MB the DoD asks for, and deliberately not a round number of
/// blocks: a chunking bug that only shows on a ragged tail is exactly the kind
/// this is here to catch.
const BIG: usize = 5 * 1024 * 1024 + 777;

#[tokio::test]
async fn the_filesystem_backend_behaves() {
    let root = std::env::temp_dir().join(format!("trazium-payloads-{}", uuid::Uuid::new_v4()));
    round_trip(&PayloadStore::Fs(FsStore::new(&root))).await;
    tokio::fs::remove_dir_all(&root).await.ok();
}

#[tokio::test]
async fn the_s3_backend_behaves() {
    let Ok(endpoint) = std::env::var("TEST_S3_ENDPOINT") else {
        eprintln!("TEST_S3_ENDPOINT unset — skipping the object storage test");
        return;
    };
    let store = S3Store::new(
        &endpoint,
        &std::env::var("TEST_S3_REGION").unwrap_or_else(|_| "auto".into()),
        &std::env::var("TEST_S3_BUCKET").expect("TEST_S3_BUCKET"),
        &std::env::var("TEST_S3_KEY").expect("TEST_S3_KEY"),
        &std::env::var("TEST_S3_SECRET").expect("TEST_S3_SECRET"),
    )
    .expect("a usable endpoint");

    let store = PayloadStore::S3(store);
    round_trip(&store).await;

    // Only the bucket can hand out a URL for someone else's client to follow.
    let hash = store.put(b"signed").await.expect("put");
    let url = store
        .signed_url(&hash, std::time::Duration::from_secs(60))
        .expect("the bucket signs");
    let fetched = reqwest::get(&url).await.expect("follow the url");
    assert!(fetched.status().is_success(), "the signature is accepted");
    assert_eq!(fetched.bytes().await.expect("body").as_ref(), b"signed");
}

/// Everything a payload store owes a caller, regardless of where the bytes go.
async fn round_trip(store: &PayloadStore) {
    let hash = store.put(b"small").await.expect("put");
    assert_eq!(hash.len(), 64, "the address is a blake3 hex digest");
    assert_eq!(store.get(&hash).await.expect("get"), b"small");

    // Same bytes, same address — twice.
    assert_eq!(store.put(b"small").await.expect("put again"), hash);

    // Different bytes, different address.
    let other = store.put(b"large-ish").await.expect("put");
    assert_ne!(other, hash);

    // The DoD's number, with a ragged tail.
    let big: Vec<u8> = (0..BIG).map(|i| (i % 251) as u8).collect();
    let big_hash = store.put(&big).await.expect("put 5MB");
    let read_back = store.get(&big_hash).await.expect("get 5MB");
    assert_eq!(read_back.len(), BIG, "every byte came back");
    assert_eq!(read_back, big);

    assert!(
        matches!(
            store.get(&"0".repeat(64)).await,
            Err(PayloadError::NotFound(_))
        ),
        "a hash nobody stored is not found, rather than empty"
    );
}
