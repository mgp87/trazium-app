---
title: Security
description: What protects the record, the values inside it, and the boundary around a run.
---

## The record

- The events table is append-only **by grant**: the application role has no
  `UPDATE` and no `DELETE`. That is tested in CI, not assumed.
- Every event is hashed over its canonical form and its predecessor, so a
  change to any row invalidates everything after it.
- `chain_heads` is written in the same transaction as the event it points at,
  which is what makes an append atomic.

## Tenancy

Row-level security on every data table, with `SET LOCAL app.tenant_id` issued by
middleware per request. Isolation sits below the application, so an application
bug is not a data breach. See [Tenancy](/concepts/tenancy/).

## Secrets

Envelope encryption — master key, per-tenant data key, AES-256-GCM per value.
Resolved in memory immediately before use, registered in the logger denylist for
the lifetime of the run, and never returned by any endpoint. See
[Secrets](/concepts/secrets/).

## Tokens

Hashed with argon2. Values are shown once at creation and cannot be recovered.
Scopes are least-privilege by design — see [Tenancy](/concepts/tenancy/).

## Untrusted code

Customer transforms run in an embedded JavaScript sandbox with a CPU interrupt,
a memory ceiling, a wall-clock bound, no network and no filesystem. The
interpreter's interrupt handler is what gives a clean CPU bound rather than a
hung worker.

## Webhooks

Each webhook trigger gets a unique URL per workflow **and** environment, with
optional HMAC signature verification. A delivery whose signature does not verify
is rejected before it starts a run. See [Webhooks](/api/webhooks/).

## Transport and headers

TLS everywhere. Security headers, rate limiting and bot protection sit in front
of the API and the application. The application is not indexable and sends
`noindex` at the meta, header and `robots.txt` level.

## Before launch

Rate limits, security headers, anti-abuse on signup, `cargo audit` and
`pnpm audit` in CI, and an OWASP checklist archived with a date — that archive
doubles as our own CRA evidence.

## Reporting something

Email **hello@trazium.ai**. If you have found a way to write around the record,
say so plainly and we will treat it as the most serious class of bug there is —
it is the one property the entire product rests on.
