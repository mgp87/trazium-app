---
title: The chain
description: How events are hashed, what verify checks, and why run state is derived rather than stored.
---

## Run state is a fold

Most workflow engines keep a `status` column. Trazium does not. Run state is
derived by replaying events in sequence order:

```
pending → running → waiting_approval → completed | failed | cancelled
```

There is nothing to keep in sync, because there is only one thing. Recovery,
replay and evidence all fall out of that single choice.

## How an event is hashed

```
event_hash = blake3( canon(event) || prev_hash )
```

`canon` produces the canonical byte sequence a definition or event hashes over:

- keys sort, lexicographically by code point, at every depth;
- numbers normalise, so `1`, `1.0` and `1.00` are the same number;
- strings normalise to NFC;
- insignificant whitespace does not survive.

SHA-256 is computed alongside BLAKE3 for export manifests, because auditor
tooling expects SHA-256.

## What verify does

`verify` walks the chain, recomputes each hash and returns either `ok` or the
first divergence with its `seq`. It detects a tampered database field *and* a
tampered payload blob in object storage, because the payload hash is inside the
hashed event.

```
$ trazium verify 01J8F4QW7XKD3NPZ

  ✓ definition.resolve
  ✓ oversight.attest
  ✓ secrets.redact
  ✓ export.manifest
  ✖ chain.walk — divergence at seq 0144 (approval.granted)

  5 checks · 4 passed · 1 failed
$ echo $?
1
```

A record that can only report success is not a record.

## Storage shape

| Table | Purpose |
| --- | --- |
| `events` | The chain. Partitioned monthly. App role: INSERT/SELECT only |
| `chain_heads` | Latest hash per run, written in the same transaction as the event |
| `definitions` | Immutable workflow and policy versions, keyed by hash |
| `refs` | Environment pointers; every change emits `ref.updated` |

Payloads above a size threshold live in content-addressed object storage, not
in the row, and are fetched lazily through signed URLs.

## Export

An export is `events.jsonl`, the payloads it references, and
`manifest.json` carrying the chain head and both digests. The JSONL drops
straight into `jq` or Splunk, and the standalone Apache-2.0 verifier checks the
bundle without running or trusting Trazium.
