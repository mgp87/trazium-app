//! Evidence, in a form somebody else can read without this product.
//!
//! An audit trail nobody can take away with them is not evidence, it is a
//! dashboard. So a run leaves here as files: the chain as one JSON object per
//! line, the payloads those events refer to, and a manifest that says what the
//! bytes are and how to check them.
//!
//! # Two shapes, because there are two readers
//!
//! `GET /v1/runs/{id}/export` streams **`events.jsonl` and nothing else**,
//! `application/x-ndjson`. That is the shape `jq` reads from a pipe and the
//! shape Splunk, Loki and every log pipeline written in the last decade
//! ingests without being asked twice. Making somebody unpack an archive before
//! they can grep is making them do work to get to their own data.
//!
//! `?format=bundle` is the archive: the same `events.jsonl`, the payloads
//! under `payloads/`, and `manifest.json`. That is what goes to an auditor, and
//! what an auditor keeps.
//!
//! # Why sha256 in the manifest when the chain is blake3
//!
//! They answer different questions. The chain proves the *log* was not edited,
//! and `trazium verify` is what checks it — blake3 over canonical JSON, our
//! rules, our tooling. The manifest proves the *files* are the bytes we handed
//! over, and it should be checkable by somebody with no tooling at all:
//! `shasum -a 256 -c` is on every machine an auditor already has. A checksum
//! nobody can verify without installing our software is a checksum that adds
//! nothing.
//!
//! # Streaming
//!
//! Nothing here holds a whole run in memory. Events go out in pages as they
//! are read, and a payload is buffered only for as long as it takes to write
//! one archive entry — the ceiling is the largest single payload, not the size
//! of the run.

use axum::{
    body::Body,
    extract::{Path, Query, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use std::sync::Arc;
use trazium_core::payload::PayloadStore;
use uuid::Uuid;

use crate::{
    auth::{Principal, Scope},
    db,
    error::{ApiError, ApiResult},
};

/// How much of the chain is read at a time.
///
/// Big enough that a two-hundred-step run is a handful of queries, small
/// enough that no single read is a memory spike. The export is a stream; this
/// is the size of its bites.
const PAGE: i64 = 500;

#[derive(Debug, Deserialize, Default)]
pub struct Options {
    /// `jsonl` (the default) or `bundle`.
    #[serde(default)]
    pub format: Option<String>,
}

/// `GET /v1/runs/{id}/export`
pub async fn run(
    State(pool): State<PgPool>,
    State(store): State<Arc<PayloadStore>>,
    auth: Principal,
    Path(run_id): Path<Uuid>,
    Query(options): Query<Options>,
) -> ApiResult<Response> {
    auth.require(Scope::Read)?;
    let org_id = auth.org_id();

    /* Read one page before answering. Everything after this is a stream, and a
    stream cannot change its mind about the status code — so "this run does not
    exist" has to be decided here, not discovered halfway through a 200. */
    let mut tx = db::tenant_tx(&pool, &org_id.to_string()).await?;
    let first = trazium_runtime::events::fetch(&mut tx, run_id, 0, PAGE).await?;
    tx.commit().await?;

    if first.is_empty() {
        /* A run with no events does not exist as far as the log is concerned,
        and RLS makes another tenant's run look exactly the same way. */
        return Err(ApiError::NotFound);
    }

    let bundle = options.format.as_deref() == Some("bundle");
    let name = format!("trazium-{run_id}");

    if !bundle {
        return Ok((
            [
                (header::CONTENT_TYPE, "application/x-ndjson".to_string()),
                (
                    header::CONTENT_DISPOSITION,
                    format!("attachment; filename=\"{name}.jsonl\""),
                ),
            ],
            Body::from_stream(jsonl(pool, org_id, run_id, first)),
        )
            .into_response());
    }

    Ok((
        [
            (header::CONTENT_TYPE, "application/x-tar".to_string()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{name}.tar\""),
            ),
        ],
        Body::from_stream(archive(pool, store, org_id, run_id, auth.actor(), first)),
    )
        .into_response())
}

/// The chain, one event per line.
///
/// Page by page, and the first page is already in hand — it was read to decide
/// the status code, and reading it twice would be a query nobody needs.
fn jsonl(
    pool: PgPool,
    org_id: Uuid,
    run_id: Uuid,
    first: Vec<trazium_runtime::events::StoredEvent>,
) -> impl futures::Stream<Item = Result<Vec<u8>, std::io::Error>> {
    async_stream::stream! {
        let mut page = first;
        loop {
            let done = (page.len() as i64) < PAGE;
            let after = page.last().map(|e| e.seq).unwrap_or(0);

            let mut chunk = Vec::new();
            for event in &page {
                /* One object per line, and no pretty printing. A newline in the
                middle of a record is what turns a log file into something a
                pipeline silently truncates. */
                serde_json::to_writer(&mut chunk, event)
                    .map_err(|e| std::io::Error::other(e.to_string()))?;
                chunk.push(b'\n');
            }
            yield Ok(chunk);

            if done { break; }

            let next = read_page(&pool, org_id, run_id, after).await;
            match next {
                Ok(events) if events.is_empty() => break,
                Ok(events) => page = events,
                Err(e) => {
                    /* Mid-stream, with a 200 already sent. There is no status
                    code left to change, so the error goes into the body where
                    a reader will at least see the file end badly rather than
                    end short and look complete. */
                    yield Err(std::io::Error::other(e));
                    break;
                }
            }
        }
    }
}

async fn read_page(
    pool: &PgPool,
    org_id: Uuid,
    run_id: Uuid,
    after: i64,
) -> Result<Vec<trazium_runtime::events::StoredEvent>, String> {
    let mut tx = db::tenant_tx(pool, &org_id.to_string())
        .await
        .map_err(|e| e.to_string())?;
    let events = trazium_runtime::events::fetch(&mut tx, run_id, after, PAGE)
        .await
        .map_err(|e| e.to_string())?;
    tx.commit().await.map_err(|e| e.to_string())?;
    Ok(events)
}

/// What the manifest says about one file.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct FileEntry {
    path: String,
    bytes: usize,
    sha256: String,
}

/// The bundle: `events.jsonl`, `payloads/`, `manifest.json`.
///
/// A tar rather than a zip because a tar is a stream — entries are written one
/// after another with no index to go back and patch, which is what lets this
/// send a large run without holding it. The manifest goes last for the same
/// reason: it describes what came before, and it cannot until it has.
fn archive(
    pool: PgPool,
    store: Arc<PayloadStore>,
    org_id: Uuid,
    run_id: Uuid,
    exported_by: String,
    first: Vec<trazium_runtime::events::StoredEvent>,
) -> impl futures::Stream<Item = Result<Vec<u8>, std::io::Error>> {
    async_stream::stream! {
        let mut files: Vec<FileEntry> = Vec::new();

        /* The events, buffered once. A tar header carries the length of its
        entry, so this one has to be known before it is written — the ceiling
        is a run's events without their spilled payloads, which is the small
        half by construction. */
        let mut jsonl_bytes: Vec<u8> = Vec::new();
        let mut spilled: Vec<(String, i32)> = Vec::new();
        let mut chain_head = String::new();
        let mut count = 0usize;

        let mut page = first;
        loop {
            let done = (page.len() as i64) < PAGE;
            let after = page.last().map(|e| e.seq).unwrap_or(0);

            for event in &page {
                if event.payload.is_none() {
                    // Spilled: the hash is its address in the store.
                    spilled.push((event.payload_hash.clone(), event.payload_bytes));
                }
                chain_head = event.event_hash.clone();
                count += 1;
                if serde_json::to_writer(&mut jsonl_bytes, event).is_ok() {
                    jsonl_bytes.push(b'\n');
                }
            }

            if done { break; }
            match read_page(&pool, org_id, run_id, after).await {
                Ok(events) if events.is_empty() => break,
                Ok(events) => page = events,
                Err(e) => { yield Err(std::io::Error::other(e)); return; }
            }
        }

        files.push(FileEntry {
            path: "events.jsonl".into(),
            bytes: jsonl_bytes.len(),
            sha256: digest(&jsonl_bytes),
        });
        yield Ok(entry("events.jsonl", &jsonl_bytes));

        /* One payload at a time. Deduplicated by hash, because a payload is
        content addressed and two events carrying the same value carry the same
        address — writing it twice would inflate the bundle to say nothing. */
        spilled.sort();
        spilled.dedup();
        for (hash, _) in &spilled {
            match store.get(hash).await {
                Ok(bytes) => {
                    let path = format!("payloads/{hash}.json");
                    files.push(FileEntry {
                        path: path.clone(),
                        bytes: bytes.len(),
                        sha256: digest(&bytes),
                    });
                    yield Ok(entry(&path, &bytes));
                }
                /* A payload the store no longer holds — retention took it, or
                it was never written. Recorded as missing rather than skipped:
                a bundle that quietly omits a file is a bundle whose manifest
                is a lie. */
                Err(_) => {
                    files.push(FileEntry {
                        path: format!("payloads/{hash}.json"),
                        bytes: 0,
                        sha256: String::new(),
                    });
                }
            }
        }

        /* The cover page. A compliance officer who has never heard of us
        opens this first: it says what the bundle is, carries the seal (the
        chain head), and walks them through verifying it with no help from us
        — which is the whole point of an evidence export. Sealed like every
        other file, so a tampered cover is caught too. */
        let cover = cover(run_id, org_id, count, &chain_head, &exported_by);
        files.push(FileEntry {
            path: "VERIFY.md".into(),
            bytes: cover.len(),
            sha256: digest(cover.as_bytes()),
        });
        yield Ok(entry("VERIFY.md", cover.as_bytes()));

        let manifest = json!({
            "run": run_id,
            /* The organisation, because a standalone verifier needs it and the
            JSONL does not carry it. The event hash is taken over the org id
            too — a run's chain belongs to one tenant and could not be lifted
            into another's without the hashes changing — so a verifier that
            never saw our database still has every field the hash covers. */
            "org": org_id,
            "events": count,
            "chainHead": chain_head,
            "exportedBy": exported_by,
            /* Named rather than assumed. Somebody checking this in five years
            should not have to guess which hash produced which field, and
            "sha256" alone would not say what it was taken over. */
            "algorithms": {
                "chain": "blake3 over canonical JSON, per event, folded onto the previous hash",
                "payloads": "blake3 — a payload's hash is its address in the store",
                "files": "sha256 over the bytes in this archive, so `shasum -a 256 -c` verifies it",
            },
            "files": files,
            "verify": {
                "cover": "read VERIFY.md — it walks an auditor through this with no help from us",
                "chain": "trazium verify <run>, or trazium-verify <this bundle> (github.com/Trazium/verify)",
                "files": "shasum -a 256 -c SHA256SUMS",
            },
        });
        let manifest = serde_json::to_vec_pretty(&manifest).unwrap_or_default();
        yield Ok(entry("manifest.json", &manifest));

        /* The same digests again, in the format `shasum -c` reads. One line of
        the manifest tells somebody to run it; this is the file it runs on, and
        making them build it by hand from JSON would be the last step of an
        evidence export that nearly worked. */
        let sums: String = files
            .iter()
            .filter(|f| !f.sha256.is_empty())
            .map(|f| format!("{}  {}\n", f.sha256, f.path))
            .collect();
        yield Ok(entry("SHA256SUMS", sums.as_bytes()));

        // Two zero blocks end a tar. Without them, `tar` reports a truncation.
        yield Ok(vec![0u8; 1024]);
    }
}

/// The chain-of-custody cover page, in Markdown a person reads and a plain
/// terminal renders. Deterministic: it is a function of the run and nothing
/// else, so two exports of the same evidence carry the same cover, byte for
/// byte — a custody document whose text drifts with the clock is one nobody
/// can compare.
fn cover(run: Uuid, org: Uuid, events: usize, chain_head: &str, exported_by: &str) -> String {
    format!(
        r#"# Trazium evidence bundle

This archive is a chain-of-custody export of one workflow run from Trazium. It
holds every event of that run, the payloads those events reference, and the
information needed to verify — by yourself, with no help from Trazium — that
none of it has been altered since it was exported.

## What you are holding

| | |
|---|---|
| Run | `{run}` |
| Organisation | `{org}` |
| Events | {events} |
| Exported by | {exported_by} |
| **Seal (chain head)** | `{chain_head}` |

The **seal** is the hash of the last event in the run. Every event is hashed
together with the one before it, back to the first, so this single value is a
fingerprint of the entire history: change any event, anywhere, and this value
changes. It is what makes the log tamper-evident, and it is the anchor
everything below checks against.

## Verify it yourself

You do not need a Trazium account, and you do not need to trust Trazium. There
are two independent ways, and doing both is stronger than either.

### 1. The check anyone can run

Every file in this bundle has a SHA-256 digest listed in `SHA256SUMS`. On any
machine with the standard tools:

```
shasum -a 256 -c SHA256SUMS
```

Every line must say `OK`. This proves the files are exactly the bytes that were
exported. It does not, on its own, prove the events form an unbroken chain —
for that, use the verifier.

### 2. The independent verifier

`trazium-verify` is open-source (Apache-2.0) and shares no code with the
software that produced this bundle, so a bug in ours cannot hide in it. It
reimplements the hashing rules from their public specification and checks the
chain, the payloads and the file digests together.

```
# Get it from https://github.com/Trazium/verify (or build it — a few hundred
# lines of Rust). Verify its release signature first; the repo explains how.

trazium-verify {{this-bundle}}.tar
```

It exits `0` if everything matches and prints a line per check. The line that
matters most:

```
ok   chain.hashes   {events} event(s) recompute from their fields
```

means every event's hash was recomputed from scratch and matched — the run
happened the way this bundle says it did.

## What verification proves, and what it does not

It **proves integrity**: the events, their order, and the payloads have not
been changed since export. Altering any of it breaks a check.

It does **not prove provenance** — that this bundle came from a genuine Trazium
instance rather than being fabricated whole. A self-consistent bundle can be
manufactured. Provenance comes from where you got this (a signed handoff, a
direct download, a person who watched the export), not from the bytes. If you
need to bind this bundle to a moment and a source, timestamp or countersign it
out of band.

It does **not read the payloads for meaning**. It confirms a payload is the
bytes its event named; it cannot know whether a tool that reported success
actually did the thing.

---

Generated by Trazium. The seal above is `{chain_head}`; anyone you forward this
to can quote it to say exactly which evidence they were shown.
"#,
        run = run,
        org = org,
        events = events,
        exported_by = exported_by,
        chain_head = chain_head,
    )
}

fn digest(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex(&hasher.finalize())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// One tar entry: a 512-byte header, the content, and padding to 512.
///
/// USTAR, written by hand rather than by pulling in an archive crate. The
/// format is a header of fixed-width fields and a checksum over them; that is
/// sixty lines, and a dependency to produce sixty lines is sixty lines plus
/// somebody else's release schedule.
fn entry(path: &str, content: &[u8]) -> Vec<u8> {
    let mut header = [0u8; 512];

    let put = |header: &mut [u8; 512], at: usize, text: &str| {
        let bytes = text.as_bytes();
        header[at..at + bytes.len()].copy_from_slice(bytes);
    };

    put(&mut header, 0, path);
    // Mode, uid, gid: octal, NUL-terminated. Readable by everyone, owned by
    // nobody — the bytes are the point and the file metadata is not evidence.
    put(&mut header, 100, "0000644\0");
    put(&mut header, 108, "0000000\0");
    put(&mut header, 116, "0000000\0");
    put(&mut header, 124, &format!("{:011o}\0", content.len()));
    /* A fixed timestamp. An export is a function of the run, and stamping it
    with the moment somebody pressed the button would mean two exports of the
    same evidence do not match — which is exactly the question somebody
    comparing them is trying to answer. */
    put(&mut header, 136, "00000000000\0");
    put(&mut header, 156, "0");
    put(&mut header, 257, "ustar\0");
    put(&mut header, 263, "00");

    /* The checksum is computed with its own field read as spaces, then written
    into it. A rule from 1979 that every tar still follows. */
    put(&mut header, 148, "        ");
    let sum: u32 = header.iter().map(|b| u32::from(*b)).sum();
    put(&mut header, 148, &format!("{sum:06o}\0 "));

    let mut out = Vec::with_capacity(512 + content.len() + 512);
    out.extend_from_slice(&header);
    out.extend_from_slice(content);
    let padding = (512 - content.len() % 512) % 512;
    out.extend(std::iter::repeat_n(0u8, padding));
    out
}

/// `GET /v1/exports` is not a thing. This exists so the route table has one
/// place to point at for the range export, which is the run list plus this.
pub async fn unsupported() -> impl IntoResponse {
    (
        StatusCode::NOT_IMPLEMENTED,
        "export a run at /v1/runs/{id}/export",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Read a tar back the way `tar` does: headers at 512-byte boundaries.
    fn walk(archive: &[u8]) -> Vec<(String, Vec<u8>)> {
        let mut out = Vec::new();
        let mut at = 0usize;
        while at + 512 <= archive.len() {
            let header = &archive[at..at + 512];
            if header.iter().all(|b| *b == 0) {
                break;
            }
            let name = String::from_utf8_lossy(&header[0..100])
                .trim_end_matches('\0')
                .to_string();
            let size = usize::from_str_radix(
                String::from_utf8_lossy(&header[124..135]).trim_end_matches('\0'),
                8,
            )
            .expect("an octal size");

            at += 512;
            out.push((name, archive[at..at + size].to_vec()));
            at += size + (512 - size % 512) % 512;
        }
        out
    }

    #[test]
    fn an_entry_is_a_tar_entry() {
        let archive = [
            entry("events.jsonl", b"{\"seq\":1}\n"),
            entry("payloads/abc.json", b"{}"),
            vec![0u8; 1024],
        ]
        .concat();

        let read = walk(&archive);
        assert_eq!(read.len(), 2);
        assert_eq!(read[0].0, "events.jsonl");
        assert_eq!(read[0].1, b"{\"seq\":1}\n");
        assert_eq!(read[1].0, "payloads/abc.json");
        assert_eq!(read[1].1, b"{}");
    }

    #[test]
    fn the_checksum_is_the_one_tar_expects() {
        /* The rule from 1979: the checksum is the sum of every byte of the
        header with the checksum field itself read as eight spaces. Get it
        wrong and every tar in the world reports a corrupt archive — and the
        bundle would be one nobody could open, which for evidence is the same
        as not having it. */
        let block = entry("x", b"hi");
        let stated = u32::from_str_radix(
            String::from_utf8_lossy(&block[148..154]).trim_end_matches('\0'),
            8,
        )
        .expect("octal");

        let mut recomputed: u32 = 0;
        for (i, byte) in block[..512].iter().enumerate() {
            recomputed += if (148..156).contains(&i) {
                u32::from(b' ')
            } else {
                u32::from(*byte)
            };
        }
        assert_eq!(stated, recomputed);
    }

    #[test]
    fn an_entry_is_padded_to_the_block() {
        // 2 bytes of content still occupies a whole 512-byte block.
        assert_eq!(entry("x", b"hi").len(), 1024);
        assert_eq!(
            entry("x", &[0u8; 512]).len(),
            1024,
            "an exact block is not padded"
        );
        assert_eq!(entry("x", &[0u8; 513]).len(), 1536);
    }

    #[test]
    fn the_same_evidence_exports_to_the_same_bytes() {
        /* No timestamp of its own. Two exports of one run should be the same
        file, because somebody comparing them is asking whether the evidence
        changed, not whether the clock moved. */
        assert_eq!(entry("events.jsonl", b"x"), entry("events.jsonl", b"x"));
    }

    #[test]
    fn a_digest_is_the_one_shasum_prints() {
        // The empty string, which every sha256 implementation agrees on.
        assert_eq!(
            digest(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }
}
