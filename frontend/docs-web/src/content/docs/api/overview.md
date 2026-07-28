---
title: API overview
description: Authentication, scopes, tenancy and errors for the /v1 API.
---

:::caution[Status]
The Rust core is in development ahead of the 4 November 2026 launch. Pages are
marked **Planned** where the surface is specified but not yet shippable, so you
can design against it without being surprised by it.
:::

Everything the CLI does, `/v1` does; everything the application does goes
through those same endpoints. There is no privileged internal route — that is
the only reason the record cannot be written around.

Base URL: `https://trazium.app/v1`

## Authentication

Bearer tokens, issued per organisation:

```bash
curl https://trazium.app/v1/runs \
  -H "Authorization: Bearer trz_live_…"
```

Token values are shown once, at creation; only an argon2 hash is stored.

## Scopes

| Scope | Grants |
| --- | --- |
| `read` | List and read runs, events, definitions, refs, secret metadata |
| `write` | Push definitions, create secrets, act on approvals |
| `deploy` | Move refs between environments |
| `admin` | Manage members and tokens |

An auditor role maps to `read` alone: it can read every record and change none
of them.

## Tenancy

Isolation is enforced by Postgres row-level security, below the application.
Middleware issues `SET LOCAL app.tenant_id` per request; the CLI, the app and
webhooks all pass through the same middleware. An application bug is not a data
breach.

## Errors

Errors are JSON with a stable `error` code:

```json
{ "error": "secret_missing", "message": "Definition references {{secrets.slack_bot_token}}, which does not exist in prod." }
```

| Status | When |
| --- | --- |
| `401` | Missing or invalid token |
| `403` | Token lacks the required scope |
| `404` | Not found, or not visible to this tenant |
| `409` | Conflict, such as promoting to a ref that moved underneath you |
| `422` | The request was understood but refused — see `error` |
| `429` | Rate limited |

## Limits

Per-run bounds are tiered and enforced: 30 minutes wall clock, 10 MB per step
payload, 500 steps. A breach ends the run with `run.failed {limit_exceeded}`
naming the limit and the value, rather than a generic crash.
