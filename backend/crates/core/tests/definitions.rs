//! One definition, two doors.
//!
//! `packages/definition-vectors.json` carries each case twice: as the object
//! the editor holds and hashes, and as the file a customer commits and pushes.
//! The browser asserts the first against the pinned hash
//! (`src/lib/canon.test.ts`); this asserts the second. If the two ever drift, a
//! definition pushed from the UI and the identical file pushed by curl would
//! land as two versions — which is the failure this file exists to make loud.
//!
//! It also pins the published JSON Schema. Regenerate with:
//!
//!   TRAZIUM_BLESS=1 cargo test -p trazium-core --test definitions

use serde_json::Value;
use trazium_core::def::Definition;

const SCHEMA_PATH: &str = "../../../packages/workflow-v1.schema.json";

#[test]
fn the_file_and_the_canvas_agree() {
    let raw = include_str!("../../../../packages/definition-vectors.json");
    let doc: Value = serde_json::from_str(raw).expect("vectors file is JSON");
    let vectors = doc["vectors"].as_array().expect("vectors is an array");
    assert!(!vectors.is_empty(), "an empty corpus proves nothing");

    for v in vectors {
        let name = v["name"].as_str().unwrap_or("<unnamed>");
        let yaml = v["yaml"].as_str().expect("every vector carries its file");

        let def = Definition::parse(yaml).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(
            def.hash().expect("hashable"),
            v["hash"].as_str().unwrap_or_default(),
            "the file and the canvas hash differently: {name}"
        );

        // And the file survives a trip through this parser unchanged.
        let reparsed = Definition::parse(&serde_json::to_string(&def).expect("serialises"))
            .unwrap_or_else(|e| panic!("{name} (round trip): {e}"));
        assert_eq!(reparsed.hash().unwrap(), def.hash().unwrap());
    }
}

#[test]
fn the_published_schema_is_the_one_this_build_enforces() {
    let generated = trazium_core::def::json_schema();

    if std::env::var("TRAZIUM_BLESS").is_ok() {
        std::fs::write(
            SCHEMA_PATH,
            serde_json::to_string_pretty(&generated).expect("schema serialises") + "\n",
        )
        .expect("write the schema");
        return;
    }

    let published: Value =
        serde_json::from_str(include_str!("../../../../packages/workflow-v1.schema.json"))
            .expect("the published schema is JSON");

    assert_eq!(
        published, generated,
        "the checked-in schema is stale — a customer's editor would be validating \
         against rules this server no longer enforces. Regenerate: \
         TRAZIUM_BLESS=1 cargo test -p trazium-core --test definitions"
    );
}
