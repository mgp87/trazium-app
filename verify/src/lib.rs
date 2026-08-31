//! Verifying a Trazium evidence export, from the outside.
//!
//! A `trazium export --bundle` is a tar holding `events.jsonl`, the payloads
//! those events point at, a `manifest.json` and a `SHA256SUMS`. This checks
//! four things, and each answers a different question a sceptic would ask:
//!
//!   1. **the files are the bytes the manifest describes** — sha256 of every
//!      archived file against the manifest. Catches a byte changed anywhere.
//!   2. **the chain links** — each event's `prevHash` is the one before it's
//!      `eventHash`, and the first is genesis. Catches a reordered, inserted or
//!      deleted event.
//!   3. **each event hashes to what it claims** — `eventHash` recomputed as
//!      `blake3(canon(event) || prevHash)`. Catches any field edited in place.
//!   4. **each payload is the bytes its event names** — blake3 of the payload
//!      against the `payloadHash` on the event.
//!
//! Nothing here trusts Trazium. The canonicalisation is reimplemented from the
//! spec in `canon.rs`; the only shared knowledge is the format, which is
//! written down and public.

pub mod canon;

use serde_json::Value;
use std::collections::HashMap;

/// A file pulled out of the archive: its path and its bytes.
pub struct File {
    pub path: String,
    pub bytes: Vec<u8>,
}

/// What one check concluded.
pub struct Finding {
    pub check: &'static str,
    pub ok: bool,
    pub detail: String,
}

impl Finding {
    fn pass(check: &'static str, detail: impl Into<String>) -> Self {
        Finding {
            check,
            ok: true,
            detail: detail.into(),
        }
    }
    fn fail(check: &'static str, detail: impl Into<String>) -> Self {
        Finding {
            check,
            ok: false,
            detail: detail.into(),
        }
    }
}

/// The genesis hash a run's first event chains onto: the empty string.
const GENESIS: &str = "";

/// Verify a bundle, given every file in it. Returns one finding per check.
///
/// The caller has already pulled the files out of the tar (or off disk); this
/// is the part with no I/O, so it is the part worth testing exhaustively.
pub fn verify(files: &[File]) -> Vec<Finding> {
    let mut findings = Vec::new();
    let by_path: HashMap<&str, &[u8]> = files
        .iter()
        .map(|f| (f.path.as_str(), f.bytes.as_slice()))
        .collect();

    // ---- 1. the files are the bytes the manifest describes
    let manifest = match by_path
        .get("manifest.json")
        .map(|b| serde_json::from_slice::<Value>(b))
    {
        Some(Ok(m)) => m,
        _ => {
            findings.push(Finding::fail(
                "manifest",
                "no readable manifest.json in the bundle",
            ));
            return findings;
        }
    };

    let org = manifest["org"].as_str().unwrap_or_default().to_string();
    if org.is_empty() {
        findings.push(Finding::fail(
            "manifest",
            "the manifest names no organisation, so the event hashes cannot be recomputed \
             — this bundle predates self-contained verification",
        ));
    }

    let listed = manifest["files"].as_array().cloned().unwrap_or_default();
    let mut file_failures = 0;
    for entry in &listed {
        let path = entry["path"].as_str().unwrap_or_default();
        let claimed = entry["sha256"].as_str().unwrap_or_default();
        if claimed.is_empty() {
            // The manifest marks a payload the store no longer held as empty.
            // Honest, and nothing to check.
            continue;
        }
        match by_path.get(path) {
            None => {
                file_failures += 1;
                findings.push(Finding::fail(
                    "files",
                    format!("{path}: in the manifest, not in the archive"),
                ));
            }
            Some(bytes) => {
                let actual = canon::sha256_hex(bytes);
                if actual != claimed {
                    file_failures += 1;
                    findings.push(Finding::fail(
                        "files",
                        format!(
                            "{path}: sha256 is {}, the manifest says {}",
                            short(&actual),
                            short(claimed)
                        ),
                    ));
                }
            }
        }
    }
    if file_failures == 0 {
        findings.push(Finding::pass(
            "files",
            format!("{} file(s) match the manifest", listed.len()),
        ));
    }

    /* SHA256SUMS is the convenience file `shasum -a 256 -c` reads, and it
    duplicates the manifest's digests. Duplicated, so it is checked: a digest
    edited in one and not the other is a bundle that passes one tool and fails
    the other, and an evidence file must not be able to say two things. */
    if let Some(sums) = by_path.get("SHA256SUMS") {
        let mut sum_failures = 0;
        for line in String::from_utf8_lossy(sums).lines() {
            let Some((claimed, path)) = line.split_once("  ") else {
                continue;
            };
            match by_path.get(path.trim()) {
                Some(bytes) if canon::sha256_hex(bytes) == claimed.trim() => {}
                _ => {
                    sum_failures += 1;
                    findings.push(Finding::fail(
                        "sums",
                        format!("{}: SHA256SUMS does not match the file", path.trim()),
                    ));
                }
            }
        }
        if sum_failures == 0 {
            findings.push(Finding::pass(
                "sums",
                "SHA256SUMS matches every file it lists",
            ));
        }
    }

    // ---- events: parse events.jsonl once, then run checks 2, 3, 4 over it
    let Some(jsonl) = by_path.get("events.jsonl") else {
        findings.push(Finding::fail("events", "no events.jsonl in the bundle"));
        return findings;
    };

    let events: Vec<Value> = String::from_utf8_lossy(jsonl)
        .lines()
        .filter(|l| !l.trim().is_empty())
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect();

    if events.is_empty() {
        findings.push(Finding::fail(
            "events",
            "events.jsonl held no readable events",
        ));
        return findings;
    }

    // ---- 2 & 3. chain linkage and per-event recomputation, in one walk
    let mut prev = GENESIS.to_string();
    let mut link_break: Option<String> = None;
    let mut hash_break: Option<String> = None;

    for event in &events {
        let seq = event["seq"].as_i64().unwrap_or(-1);
        let stated_prev = event["prevHash"].as_str().unwrap_or_default();
        let stated_hash = event["eventHash"].as_str().unwrap_or_default();

        if link_break.is_none() && stated_prev != prev {
            link_break = Some(format!(
                "seq {seq}: prevHash is {}, but the event before ends at {}",
                short(stated_prev),
                short(&prev),
            ));
        }

        if hash_break.is_none() && !org.is_empty() {
            let recomputed = recompute(&org, event);
            if recomputed.as_deref() != Some(stated_hash) {
                hash_break = Some(format!(
                    "seq {seq}: eventHash is {}, recomputes to {}",
                    short(stated_hash),
                    recomputed
                        .as_deref()
                        .map(short)
                        .unwrap_or_else(|| "<uncanonicalisable>".into()),
                ));
            }
        }

        prev = stated_hash.to_string();
    }

    match link_break {
        None => findings.push(Finding::pass(
            "chain.links",
            format!("{} event(s) link from genesis", events.len()),
        )),
        Some(detail) => findings.push(Finding::fail("chain.links", detail)),
    }
    match hash_break {
        Some(detail) => findings.push(Finding::fail("chain.hashes", detail)),
        None if org.is_empty() => {} // already reported; not claimed either way
        None => findings.push(Finding::pass(
            "chain.hashes",
            format!("{} event(s) recompute from their fields", events.len()),
        )),
    }

    // The manifest's chainHead is what a future append chains onto. It must be
    // the last event's hash, or the manifest describes a different run.
    if let Some(head) = manifest["chainHead"].as_str() {
        if head != prev {
            findings.push(Finding::fail(
                "chain.head",
                format!(
                    "the manifest's head is {}, the chain ends at {}",
                    short(head),
                    short(&prev)
                ),
            ));
        } else {
            findings.push(Finding::pass(
                "chain.head",
                "the manifest's head is where the chain ends",
            ));
        }
    }

    // ---- 4. each payload is the bytes its event names
    let mut payload_break: Option<String> = None;
    for event in &events {
        let seq = event["seq"].as_i64().unwrap_or(-1);
        let claimed = event["payloadHash"].as_str().unwrap_or_default();

        // Inline: the payload rode with the event. Spilled: it is a file.
        let actual = if let Some(payload) = event.get("payload").filter(|p| !p.is_null()) {
            canon::canonicalise(payload).map(|c| canon::blake3_hex(c.as_bytes()))
        } else {
            by_path
                .get(format!("payloads/{claimed}.json").as_str())
                .map(|bytes| canon::blake3_hex(bytes))
        };

        match actual {
            Some(a) if a == claimed => {}
            // A spilled payload the manifest listed as missing is not a break —
            // retention takes payloads and keeps the chain. A payload present
            // but wrong is.
            None if is_missing(&manifest, claimed) => {}
            Some(a) if payload_break.is_none() => {
                payload_break = Some(format!(
                    "seq {seq}: payload hashes to {}, the event names {}",
                    short(&a),
                    short(claimed)
                ));
            }
            None if payload_break.is_none() => {
                payload_break = Some(format!(
                    "seq {seq}: the payload {} is neither inline nor in the archive",
                    short(claimed)
                ));
            }
            _ => {}
        }
    }
    match payload_break {
        None => findings.push(Finding::pass(
            "payloads",
            "every present payload matches its event",
        )),
        Some(detail) => findings.push(Finding::fail("payloads", detail)),
    }

    findings
}

/// Recompute an event's hash the way the chain did: the canonical form of the
/// event's own fields, with the previous hash appended, through blake3.
///
/// The field set and their names are the contract. `org` comes from the
/// manifest because the JSONL — the shape a log pipeline reads — does not carry
/// it, but the hash is taken over it.
fn recompute(org: &str, event: &Value) -> Option<String> {
    let mut fields = serde_json::Map::new();
    fields.insert("org_id".into(), Value::String(org.to_string()));
    fields.insert("run_id".into(), event["runId"].clone());
    fields.insert("seq".into(), event["seq"].clone());
    fields.insert("event_type".into(), event["type"].clone());
    fields.insert("actor".into(), event["actor"].clone());
    fields.insert("node".into(), event["node"].clone());
    fields.insert("payload_hash".into(), event["payloadHash"].clone());
    fields.insert("payload_bytes".into(), event["payloadBytes"].clone());
    fields.insert("created_at".into(), event["createdAt"].clone());

    let mut bytes = canon::canonicalise(&Value::Object(fields))?.into_bytes();
    bytes.extend_from_slice(event["prevHash"].as_str().unwrap_or_default().as_bytes());
    Some(canon::blake3_hex(&bytes))
}

fn is_missing(manifest: &Value, hash: &str) -> bool {
    manifest["files"]
        .as_array()
        .map(|files| {
            files.iter().any(|f| {
                f["path"].as_str() == Some(&format!("payloads/{hash}.json"))
                    && f["sha256"].as_str().unwrap_or_default().is_empty()
            })
        })
        .unwrap_or(false)
}

fn short(hash: &str) -> String {
    if hash.len() <= 12 {
        hash.to_string()
    } else {
        format!("{}…", &hash[..12])
    }
}

/// Read a USTAR archive into its files. No compression, no extensions — the
/// exporter writes plain USTAR, and reading exactly that is fewer places for
/// a surprise than a general tar library.
pub fn untar(archive: &[u8]) -> Vec<File> {
    let mut files = Vec::new();
    let mut at = 0usize;
    while at + 512 <= archive.len() {
        let header = &archive[at..at + 512];
        if header.iter().all(|b| *b == 0) {
            break; // the two zero blocks that end a tar
        }
        /* Verify the header's own checksum: the sum of its bytes with the
        checksum field read as spaces (the rule every tar follows). A flip
        anywhere in the header — including the fields untar does not otherwise
        read — breaks this, so a corrupt header cannot pass as a valid entry
        that simply points somewhere else. */
        let stated = usize::from_str_radix(
            String::from_utf8_lossy(&header[148..154])
                .trim_end_matches(['\0', ' '])
                .trim(),
            8,
        )
        .unwrap_or(usize::MAX);
        let sum: usize = header
            .iter()
            .enumerate()
            .map(|(i, b)| {
                if (148..156).contains(&i) {
                    b' ' as usize
                } else {
                    *b as usize
                }
            })
            .sum();
        if sum != stated {
            break; // a corrupt header ends the readable archive
        }

        let name = String::from_utf8_lossy(&header[0..100])
            .trim_end_matches('\0')
            .to_string();
        let size = usize::from_str_radix(
            String::from_utf8_lossy(&header[124..135])
                .trim_end_matches(['\0', ' '])
                .trim(),
            8,
        )
        .unwrap_or(0);
        at += 512;
        if at + size > archive.len() {
            break;
        }
        files.push(File {
            path: name,
            bytes: archive[at..at + size].to_vec(),
        });
        at += size + (512 - size % 512) % 512;
    }
    files
}
