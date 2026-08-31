//! The test that matters: a bundle the real exporter produced, checked by this
//! independent reimplementation.
//!
//! `fixtures/real-export.tar` was written by Trazium's own `/v1/runs/{id}/export`
//! against a live run. Nothing in this crate helped make it. If the two
//! implementations of canonical JSON ever drift, this fails — which is the
//! whole reason the verifier does not share the exporter's code.

use trazium_verify::{untar, verify, File};

const REAL: &[u8] = include_bytes!("fixtures/real-export.tar");

#[test]
fn a_real_export_verifies() {
    let files = untar(REAL);
    assert!(!files.is_empty(), "the fixture is a readable tar");
    assert!(
        files.iter().any(|f| f.path == "events.jsonl"),
        "with the chain in it: {:?}",
        files.iter().map(|f| &f.path).collect::<Vec<_>>()
    );
    assert!(
        files.iter().any(|f| f.path.starts_with("payloads/")),
        "and the payloads the events point at"
    );

    let findings = verify(&files);
    for f in &findings {
        assert!(
            f.ok,
            "a real export should pass every check: {} — {}",
            f.check, f.detail
        );
    }
    for check in [
        "files",
        "chain.links",
        "chain.hashes",
        "chain.head",
        "payloads",
    ] {
        assert!(
            findings.iter().any(|f| f.check == check && f.ok),
            "the {check} check ran and passed"
        );
    }
}

/// A minimal USTAR writer, so a test can flip a byte inside a file and repack.
/// It is the exporter's own format, reproduced here rather than depended on.
fn tar(files: &[File]) -> Vec<u8> {
    let mut out = Vec::new();
    for f in files {
        let mut header = [0u8; 512];
        let put = |h: &mut [u8; 512], at: usize, t: &str| {
            h[at..at + t.len()].copy_from_slice(t.as_bytes());
        };
        put(&mut header, 0, &f.path);
        put(&mut header, 100, "0000644\0");
        put(&mut header, 108, "0000000\0");
        put(&mut header, 116, "0000000\0");
        put(&mut header, 124, &format!("{:011o}\0", f.bytes.len()));
        put(&mut header, 136, "00000000000\0");
        put(&mut header, 156, "0");
        put(&mut header, 257, "ustar\0");
        put(&mut header, 263, "00");
        put(&mut header, 148, "        ");
        let sum: u32 = header.iter().map(|b| u32::from(*b)).sum();
        put(&mut header, 148, &format!("{sum:06o}\0 "));

        out.extend_from_slice(&header);
        out.extend_from_slice(&f.bytes);
        out.extend(std::iter::repeat_n(0u8, (512 - f.bytes.len() % 512) % 512));
    }
    out.extend(std::iter::repeat_n(0u8, 1024));
    out
}

#[test]
fn one_byte_changed_in_any_file_is_caught() {
    /* The DoD, made mechanical. For every file in the bundle, flip a byte in
    the middle of its content, repack, and insist a check fails. This is the
    exact claim the product makes: you cannot alter the evidence — an event, a
    payload, the manifest's own numbers — without it being noticed. */
    let files = untar(REAL);
    assert!(files.len() >= 4, "events, payloads, manifest, sums");

    /* The evidence files — events.jsonl and every payload — where the manifest
    and the chain cover every byte. The manifest and SHA256SUMS carry a few
    informational fields (who exported it, when) that are not evidence and not
    hashed; those are tamper-tested against their digest regions below. */
    let evidence: Vec<&File> = files
        .iter()
        .filter(|f| f.path == "events.jsonl" || f.path.starts_with("payloads/"))
        .collect();
    assert!(evidence.len() >= 2);

    for target in &evidence {
        assert!(
            !target.bytes.is_empty(),
            "{} has content to tamper",
            target.path
        );
        let mut rebuilt: Vec<File> = files
            .iter()
            .map(|f| File {
                path: f.path.clone(),
                bytes: f.bytes.clone(),
            })
            .collect();

        let victim = rebuilt.iter_mut().find(|f| f.path == target.path).unwrap();
        let at = victim.bytes.len() / 2;
        victim.bytes[at] ^= 0x01;

        let findings = verify(&untar(&tar(&rebuilt)));
        assert!(
            findings.iter().any(|f| !f.ok),
            "a byte flipped in {} passed every check",
            target.path
        );
    }
}

#[test]
fn a_tampered_digest_in_the_summaries_is_caught() {
    /* The manifest and SHA256SUMS are not evidence, but they must not be able
    to lie about the evidence. Flip a hex digit inside a digest in each and
    insist the verifier notices — otherwise a bundle could carry a checksum
    that passes for altered data. */
    for summary in ["manifest.json", "SHA256SUMS"] {
        let files = untar(REAL);
        let mut rebuilt: Vec<File> = files
            .iter()
            .map(|f| File {
                path: f.path.clone(),
                bytes: f.bytes.clone(),
            })
            .collect();
        let victim = rebuilt.iter_mut().find(|f| f.path == summary).unwrap();

        /* Flip a digit inside an actual digest — a run of 64 hex chars — not
        the first hex byte anywhere, which would land in the informational run
        id the verifier does not check. A digest is a claim about a file; that
        is the thing that must not be forgeable. */
        let text = String::from_utf8_lossy(&victim.bytes).to_string();
        let mut run = 0usize;
        let mut at = None;
        for (i, c) in text.char_indices() {
            run = if c.is_ascii_hexdigit() { run + 1 } else { 0 };
            if run >= 64 {
                at = Some(i);
                break;
            }
        }
        let at = at.expect("a 64-char digest to tamper");
        victim.bytes[at] = if victim.bytes[at] == b'a' { b'b' } else { b'a' };

        assert!(
            verify(&untar(&tar(&rebuilt))).iter().any(|f| !f.ok),
            "a tampered digest in {summary} passed"
        );
    }
}

#[test]
fn a_corrupt_tar_header_is_caught() {
    // A flip inside a header — the region the manifest's file digests do not
    // cover — must not pass as a valid entry pointing elsewhere. The header
    // checksum catches it, the entry drops, and its file goes missing.
    let mut tampered = REAL.to_vec();
    tampered[481] ^= 0x01; // the prefix field: read by nothing, covered by the checksum
    let findings = verify(&untar(&tampered));
    assert!(
        untar(&tampered).len() < untar(REAL).len() || findings.iter().any(|f| !f.ok),
        "a corrupt header does not pass"
    );
}

#[test]
fn a_reordered_chain_is_caught() {
    let files = untar(REAL);
    let jsonl = files.iter().find(|f| f.path == "events.jsonl").unwrap();
    let mut lines: Vec<&str> = std::str::from_utf8(&jsonl.bytes).unwrap().lines().collect();
    assert!(lines.len() >= 3);
    lines.swap(0, 1);

    let mut tampered: Vec<File> = files
        .iter()
        .filter(|f| f.path != "events.jsonl")
        .map(|f| File {
            path: f.path.clone(),
            bytes: f.bytes.clone(),
        })
        .collect();
    tampered.push(File {
        path: "events.jsonl".into(),
        bytes: format!("{}\n", lines.join("\n")).into_bytes(),
    });

    assert!(
        verify(&tampered).iter().any(|f| !f.ok),
        "a reordered chain does not pass"
    );
}
