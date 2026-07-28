---
title: API reference
description: Endpoints for runs, events, definitions, refs, secrets and verification.
---

:::caution[Status]
The Rust core is in development ahead of the 4 November 2026 launch. Pages are
marked **Planned** where the surface is specified but not yet shippable, so you
can design against it without being surprised by it.
:::

## Runs

| Method | Path | Scope | Purpose |
| --- | --- | --- | --- |
| `GET` | `/v1/runs` | `read` | List runs. Filters: `workflow`, `env`, `state`, `since` |
| `GET` | `/v1/runs/:id` | `read` | One run |
| `GET` | `/v1/runs/:id/events` | `read` | The chain, in sequence order |
| `POST` | `/v1/runs/:id/verify` | `read` | Recompute and report |
| `POST` | `/v1/runs/:id/cancel` | `write` | Cooperative stop; requires a reason |
| `POST` | `/v1/runs/:id/replay` | `write` | Relaunch from a named step |

```bash
curl "https://trazium.app/v1/runs?env=prod&state=failed" \
  -H "Authorization: Bearer $TRAZIUM_TOKEN"
```

```json
{
  "id": "01J8F4QW7XKD3NPZ",
  "workflow": "recruiting-screen",
  "env": "prod",
  "def_hash": "b41f…9d2a",
  "state": "completed",
  "started_at": "2026-07-24T09:14:22Z",
  "steps": 12,
  "chain_ok": false,
  "diverges_at": 144
}
```

## Definitions and refs

| Method | Path | Scope | Purpose |
| --- | --- | --- | --- |
| `POST` | `/v1/definitions` | `write` | Push. Idempotent by hash |
| `GET` | `/v1/definitions/:hash` | `read` | Fetch a definition |
| `GET` | `/v1/refs` | `read` | Current pointers |
| `PUT` | `/v1/refs/:name` | `deploy` | Move a pointer; emits `ref.updated` |

## Approvals

| Method | Path | Scope | Purpose |
| --- | --- | --- | --- |
| `GET` | `/v1/approvals` | `read` | Runs parked for a decision |
| `POST` | `/v1/approvals/:run_id/grant` | `write` | Approve. Reason required |
| `POST` | `/v1/approvals/:run_id/deny` | `write` | Deny. Reason required |

The reason is written to the chain with the actor. A request without one is
refused with `422 reason_required`.

## Secrets

| Method | Path | Scope | Purpose |
| --- | --- | --- | --- |
| `GET` | `/v1/secrets` | `read` | Metadata only — never a value |
| `PUT` | `/v1/secrets/:name` | `write` | Create or rotate |
| `DELETE` | `/v1/secrets/:name` | `write` | Remove |

There is no endpoint that returns a secret value. That is not an oversight.

## Export

:::note[Planned]
:::

| Method | Path | Scope | Purpose |
| --- | --- | --- | --- |
| `GET` | `/v1/runs/:id/export` | `read` | Stream the evidence bundle |
