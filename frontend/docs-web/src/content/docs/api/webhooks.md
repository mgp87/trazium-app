---
title: Webhooks
description: Receiving events into a workflow, and verifying they came from who they claim.
---

A `trigger.webhook` node gives a workflow a unique URL, per workflow **and** per
environment. Staging cannot receive production traffic by accident.

## The URL

```
https://trazium.app/hooks/<workflow>/<environment>/<path>
```

The path comes from the node's `config.path`. The full URL is shown in the
application on the workflow's page, and printed by:

```bash
trazium refs --env prod --json
```

## Signature verification

With `hmac: true`, a delivery must carry a signature computed over the raw body
using the secret named in the node's `config.secret`:

```
X-Trazium-Signature: sha256=<hex>
X-Trazium-Timestamp: <unix seconds>
```

The signed string is `"<timestamp>.<raw body>"`. Verification is constant-time,
and a timestamp outside a small window is rejected — so a captured delivery
cannot be replayed later.

A delivery that fails verification is refused **before** a run starts. Nothing
enters the chain, because nothing happened.

```js
const signed = `${timestamp}.${rawBody}`
const expected = crypto.createHmac('sha256', secret).update(signed).digest('hex')
```

## Responses

| Status | Meaning |
| --- | --- |
| `202` | Accepted; the run id is in the body |
| `401` | Signature missing or invalid |
| `404` | No workflow at that path in that environment |
| `409` | The environment has no definition promoted to it |
| `429` | Rate limited, or the monthly run quota is exhausted |

Acceptance is not completion. The response returns as soon as the run is
admitted; watch it with `trazium runs --watch` or fetch it by id.

## Payload

The body becomes the `trigger` namespace, reachable from any node as
`{{trigger.…}}` — see [Expressions](/build/expressions/). It is stored as a
payload reference like any other, so a large body does not bloat the row.

## Retries

Send retries with the same idempotency key and Trazium will not start a second
run:

```
X-Trazium-Idempotency-Key: <your key>
```

Without one, two deliveries are two runs, which is the correct default for a
system whose whole job is recording what actually happened.
