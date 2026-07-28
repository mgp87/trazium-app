---
title: Event reference
description: Every event type, when it is emitted and what its payload carries.
---

Events are the product. Everything else is a projection of them.

## Envelope

Every event, regardless of type, carries the same envelope:

```json
{
  "seq": 144,
  "run_id": "01J8F4QW7XKD3NPZ",
  "event_type": "approval.granted",
  "actor": "user:d.okoye",
  "node": "approve",
  "payload_hash": "5ad9…c410",
  "prev_hash": "a19c…0517",
  "event_hash": "7e21…b8cf",
  "created_at": "2026-07-24T09:16:41Z"
}
```

| Field | Meaning |
| --- | --- |
| `seq` | Position in the run's chain. Gaps are impossible; divergence is detectable |
| `actor` | Who or what caused it: `user:…`, `node:…`, `provider:…`, `trigger:…`, `runtime` |
| `payload_hash` | Hash of the payload, which may live in object storage |
| `prev_hash` | The predecessor's `event_hash` |
| `event_hash` | `blake3(canon(event) ‖ prev_hash)` |

## Lifecycle

| Type | Emitted when |
| --- | --- |
| `run.started` | A trigger fires and the run is admitted |
| `run.completed` | The graph reached its end |
| `run.failed` | A node errored, or a limit was breached |
| `run.cancelled` | A person stopped it cooperatively |

`run.failed` carries `reason`; for a limit breach it also carries `limit` and
`value`.

## Nodes

| Type | Emitted when |
| --- | --- |
| `node.started` | A node begins |
| `node.completed` | A node finishes |
| `http.request` / `http.response` | An outbound call and its result |
| `secret.resolved` | A secret reference was materialised in memory |

The request and response bodies are payload references, not inline values.

## Model and agent

| Type | Payload carries |
| --- | --- |
| `llm.request` | Model string asked for, prompt hash, tool list, max tokens |
| `llm.response` | **Model the provider actually returned**, token counts, latency, response hash |
| `agent.decision` | Iteration, tool, argument hash, rationale |

The distinction between the model requested and the model returned is
deliberate: providers alias and silently upgrade, and "which model decided this"
is a question an auditor will ask.

## Oversight

| Type | Payload carries |
| --- | --- |
| `approval.requested` | Step, assignee, the question put to the human |
| `approval.granted` | Actor and **reason**, which is mandatory |
| `approval.denied` | Actor and reason |

## Control plane

| Type | Emitted when |
| --- | --- |
| `ref.updated` | An environment pointer moved. Carries `from`, `to`, `actor` |

## Reading them

```bash
trazium runs events <run_id> --json
```

```http
GET /v1/runs/:id/events
```

Events come back in sequence order. They are the input to `verify`, and they are
what an export contains — see [Evidence](/concepts/evidence/).
