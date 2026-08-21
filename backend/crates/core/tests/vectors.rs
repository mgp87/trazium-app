//! The golden vectors, shared with the browser twin.
//!
//! `packages/canon-vectors.json` is read by this test and by
//! `frontend/app/src/lib/canon.test.ts`. If the two implementations ever drift,
//! one of them fails here rather than in a customer's deploy history.

use serde_json::Value;

#[test]
fn golden_vectors_match() {
    let raw = include_str!("../../../../packages/canon-vectors.json");
    let doc: Value = serde_json::from_str(raw).expect("vectors file is JSON");
    let vectors = doc["vectors"].as_array().expect("vectors is an array");
    assert!(!vectors.is_empty(), "an empty corpus proves nothing");

    for v in vectors {
        let name = v["name"].as_str().unwrap_or("<unnamed>");
        let canon = trazium_core::canon::canonicalise(&v["input"])
            .unwrap_or_else(|e| panic!("{name}: {e}"));

        assert_eq!(
            canon,
            v["canon"].as_str().unwrap_or_default(),
            "canonical form drifted: {name}"
        );
        assert_eq!(
            trazium_core::canon::hash_bytes(canon.as_bytes()),
            v["blake3"].as_str().unwrap_or_default(),
            "hash drifted: {name}"
        );
    }
}
