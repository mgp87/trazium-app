---
title: Evidence and export
description: What verify checks, what an export contains, and how a third party checks it without trusting us.
---

## verify

```bash
trazium verify <run_id>
```

It walks the chain, recomputes every hash, and returns either `ok` or the first
divergence with its sequence number.

```
  ✓ definition.resolve
  ✓ oversight.attest
  ✓ secrets.redact
  ✓ export.manifest
  ✖ chain.walk — divergence at seq 0144 (approval.granted)

  5 checks · 4 passed · 1 failed
```

| Exit | Meaning |
| --- | --- |
| `0` | Every check passed |
| `1` | A check failed, at a named sequence number |
| `2` | The run could not be read |

Because the payload hash is inside the hashed event, `verify` detects a tampered
database field **and** a tampered payload blob in object storage.

A record that can only report success is not a record. The failing case is the
one that matters, which is why it exits non-zero and names the row.

## Export

:::note[Planned]
:::

```bash
trazium export <run_id> --out ./evidence/
```

```
evidence/01J8F4QW7XKD3NPZ/
├── events.jsonl          one event per line, in sequence order
├── payloads/             content-addressed, named by hash
└── manifest.json         chain head, algorithms, digests
```

`events.jsonl` drops straight into `jq` or Splunk. The manifest carries BLAKE3
for the chain and SHA-256 alongside it, because auditor tooling expects SHA-256
and arguing with that is not a good use of anyone's afternoon.

## The standalone verifier

:::note[Planned]
:::

A separate public repository, Apache-2.0, under 500 lines, with no dependency on
the Trazium core. It takes an export and re-checks it.

This is deliberate and it is the whole trust argument: evidence you can only
check by asking the vendor is not evidence. If Trazium disappeared tomorrow, an
export from last year would still verify.

## Retention

Evidence is kept for your plan's window. Events are partitioned monthly, so
expiry is a partition drop rather than a delete storm. When the window passes,
those events are gone — export anything you need to keep beyond it.
