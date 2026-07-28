---
title: Secrets and credentials
description: How values are stored, when they are resolved, and why there is no endpoint that returns one.
---

## The rule

A secret value never reaches the database in clear, the event log, or internal
logs. What the log records is the reference:

```yaml
token: "{{secrets.slack_bot_token}}"
```

## Resolution

Values are resolved in memory immediately before the node runs, and never
earlier. Each decrypted value is registered in the logger's denylist for the
lifetime of the run, so redaction works **by value** as well as by pattern —
a secret that leaks into a model response is still redacted on the way out.

## Storage

Envelope encryption, three layers:

1. a master key from the environment or a file,
2. a per-tenant data key, encrypted with the master key,
3. the value itself, AES-256-GCM under the data key.

Rotating the master key re-wraps data keys without touching ciphertexts.

## Write-only, deliberately

| Operation | Result |
| --- | --- |
| `GET /v1/secrets` | Metadata: name, kind, provider, who updated it, when it was last used |
| `PUT /v1/secrets/:name` | Create or rotate |
| `DELETE /v1/secrets/:name` | Remove |

There is no endpoint that returns a value, and therefore no reveal control in
the application. That is not an oversight — a value you can read back is a value
that can be exfiltrated by anything holding a `read` token.

```bash
trazium secrets list
trazium secrets set slack_bot_token      # prompts, never takes it as an argument
trazium secrets rm legacy_crm_token
```

## Promotion is blocked on missing secrets

A definition that references `{{secrets.x}}` cannot be promoted to an
environment where `x` does not exist. A broken deploy is a rejected push, not a
run that fails at three in the morning.

## BYOK

Model provider credentials work the same way. Trazium never resells inference:
calls go directly to the provider you chose, with your key, under that
provider's terms. The event records the model string the provider actually
returned — which is not always the one you asked for.
