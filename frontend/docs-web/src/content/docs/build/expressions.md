---
title: Expressions and templating
description: How a node reaches values from the trigger, earlier steps and the secret store.
---

Any string in a node's `config` can interpolate with `{{ … }}`.

## Namespaces

| Namespace | Resolves to | Example |
| --- | --- | --- |
| `trigger` | The payload that started the run | `{{trigger.id}}` |
| `input` | Output of the immediately preceding node | `{{input.score}}` |
| `steps` | Output of any earlier node, by id | `{{steps.screen.rationale}}` |
| `run` | Run metadata | `{{run.id}}`, `{{run.env}}` |
| `secrets` | The secret store, resolved in memory at execution | `{{secrets.slack_bot_token}}` |

```yaml
config:
  url: https://api.example/applications/{{trigger.id}}
  channel: "#hiring-ops"
  token: "{{secrets.slack_bot_token}}"
```

## Secrets are not ordinary interpolation

`{{secrets.x}}` is left intact in the stored definition and in the event log.
It is replaced only in memory, immediately before the node runs, and the
resolved value is added to the logger denylist for the rest of the run. See
[Secrets](/concepts/secrets/).

A definition referencing a secret that does not exist in the target environment
cannot be promoted there.

## Conditions

`logic.branch` and `logic.filter` take an expression that evaluates to a
boolean. Comparison, boolean and arithmetic operators are supported over the
namespaces above:

```yaml
expression: score < 50 && input.country == "ES"
```

A branch emits two labelled outputs, `true` and `false`, and both edges are
recorded — which path a run took is evidence, not an implementation detail.

## When you need real code

Anything an expression cannot express belongs in a `code.custom` node, which
runs sandboxed with hard CPU, memory and wall-clock limits, no network and no
filesystem. Reach for it deliberately: an expression is visible in a diff, and a
script is a thing someone has to read.

## Missing values

A reference that resolves to nothing fails the node rather than silently
substituting an empty string. A workflow that quietly posts `Dear ,` to a
customer is worse than one that stops.
