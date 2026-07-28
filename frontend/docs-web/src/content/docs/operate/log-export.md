---
title: Exporting logs to your SIEM
description: Streaming Trazium's event log into Splunk, Elastic, Datadog, Sentinel or any OpenTelemetry collector, without breaking the chain it came from.
---

Everything Trazium emits is one append-only, hash-chained event log. Most
organisations already have somewhere that every other system's logs land, and a
governance record that only exists in one vendor's console is a record nobody
reads until an auditor asks.

So the log is exportable, continuously, in the shapes those platforms accept.

## What can leave

| Stream | Contents |
| --- | --- |
| `run.events` | Every event in every run chain: type, actor, node, timestamps, payload hash, previous hash, event hash |
| `audit` | Sign-ins, token issuance and revocation, member and role changes, secret writes, limit changes |
| `refs` | Promotions and rollbacks: which definition hash moved into which environment, by whom, with the stated reason |
| `oversight` | Approvals requested, granted and denied, with the reason text and the decider |
| `verify` | Every verification, its verdict, and the sequence number of the first divergence when there is one |

Payload **hashes** always leave. Payload **bodies** are opt-in per stream and
per environment, because a payload can hold personal data and your SIEM's
retention is rarely the retention you promised a data subject. See
[Evidence](/concepts/evidence/) for what that means for erasure.

## Destinations

:::note[Planned]
Export is specified and not yet shippable. The API's event endpoints are the
supported route today — see [Events](/api/events/) for the cursor-based feed
these destinations are built on.
:::

| Destination | Transport |
| --- | --- |
| OpenTelemetry collector | OTLP/HTTP, logs signal — the route to anything OTel speaks |
| Splunk | HTTP Event Collector |
| Elastic / OpenSearch | Bulk API, one document per event |
| Datadog | Logs intake |
| Microsoft Sentinel | Log Analytics ingestion |
| Syslog | RFC 5424 over TLS |
| Object storage | Newline-delimited JSON to S3, GCS, Azure Blob or MinIO |

```yaml
# trazium.yaml
export:
  - id: soc
    stream: run.events
    destination: otlp
    endpoint: https://otel.corp.example/v1/logs
    auth: "{{secrets.otel_token}}"
    environments: [prod, preprod]
    payloads: hashes_only
  - id: cold-storage
    stream: audit
    destination: s3
    bucket: corp-audit-archive
    format: ndjson
    partition: daily
```

An export destination is configuration like anything else: it lives in the
workflow file, it is versioned, and changing one is a promotion with an actor
and a reason attached.

## The shape of an exported event

```json
{
  "seq": 1051,
  "run_id": "6f3a91c4-…",
  "workflow": "recruiting-screen",
  "environment": "prod",
  "type": "http.request",
  "actor": "node:enrich_lead",
  "created_at": "2026-07-28T13:44:02.118Z",
  "payload_hash": "4a2c…91be",
  "prev_hash": "8c04…71fe",
  "event_hash": "b41f…9d2a",
  "definition_hash": "9d17…03ac"
}
```

Field names are stable and snake_case across every destination, so a dashboard
built against the S3 archive works against the OTLP stream unchanged.

## Delivery, and what it does not promise

- **At-least-once.** A destination that times out is retried with backoff.
  Deduplicate on `event_hash`, which is unique per event by construction.
- **Ordered per run.** Events within a run arrive in sequence order. Across
  runs, ordering is by arrival — a SIEM is not the chain.
- **Backfilled after an outage.** The exporter holds a cursor; when a
  destination recovers, it resumes from the last acknowledged event rather than
  from now.
- **Never lossy in the source.** An export failure never blocks a run and never
  drops an event from the chain. The chain is the record; the export is a copy.

## The copy is not the evidence

This matters more than it sounds.

A SIEM ingests, indexes, transforms and ages out. That is what it is for, and it
is why an exported log cannot be the thing you verify against: nothing in
Splunk's index proves that what it holds is what Trazium wrote.

The chain in Trazium is the record. `trazium verify` walks it, and a signed
export manifest is what you hand to an auditor. What lands in your SIEM is
operational — alerting, correlation with the rest of your estate, the dashboard
on the wall — and it is genuinely useful for all of those.

Send both. Just do not confuse which one answers "prove it".

## Alerting on what matters

The three events worth a page:

| Event | Why |
| --- | --- |
| `verify` with a non-zero exit | A chain no longer reconciles. Nothing else on this list is more urgent |
| `ref.updated` into a protected environment | Something reached production; the reason is in the payload |
| `approval.denied` | A human stopped a run, and someone should know why |
