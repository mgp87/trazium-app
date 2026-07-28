---
title: The workflow file
description: The YAML you commit, what each key means, and what happens to it.
---

YAML is the versionable source of truth — the artefact you review in a pull
request and keep in git. Internally it is always transformed: to JSON/JSONB in
Postgres and to Rust structs in the core, for type safety.

## Shape

```yaml
version: 1
name: recruiting-screen

nodes:
  - id: inbound
    type: trigger.webhook
    position: { x: 0, y: 120 }
    config:
      path: /hooks/applications
      hmac: true

  - id: screen
    type: model.agent
    position: { x: 520, y: 120 }
    config:
      provider: anthropic
      model: claude-sonnet-5
      max_iterations: 6
      budget_usd: 0.5
      tools:
        - score_candidate

  - id: gate
    type: logic.branch
    position: { x: 780, y: 120 }
    config:
      expression: score < 50

  - id: approve
    type: approval
    position: { x: 1040, y: 24 }
    config:
      assignee: recruiting@example.com
      question: Reject this candidate?

edges:
  - { from: inbound, to: screen }
  - { from: screen, to: gate }
  - { from: gate, to: approve, when: "true" }
```

## Keys

| Key | Required | Notes |
| --- | --- | --- |
| `version` | yes | Schema version. `1` today |
| `name` | yes | Slug-like, unique per organisation |
| `nodes[].id` | yes | Unique within the definition; referenced by edges |
| `nodes[].type` | yes | See the [node reference](/build/nodes/) |
| `nodes[].position` | yes | Canvas coordinates — part of the definition |
| `nodes[].config` | depends | Keys per node type |
| `edges[].from`, `edges[].to` | yes | Node ids |
| `edges[].when` | branch only | Which labelled output the edge leaves from |

### Why position is in the file

The definition is what the system executed **and** what a reviewer looked at.
If layout lived outside it, those two could disagree, and a diff would not show
that someone rearranged the graph. Moving a node therefore changes the hash.

## What happens on push

1. The file is parsed.
2. The parsed document — not the file — is canonicalised: keys sort, numbers
   normalise, strings become NFC, insignificant whitespace does not survive.
3. The canonical bytes are hashed with BLAKE3. That hash **is** the definition.
4. Insertion is idempotent by hash, so pushing the same content twice is a no-op.

Reindenting a file does not create a new version. Changing a value does.

## Validation

Rejected before it is accepted:

- no trigger, or more than one trigger;
- a node not reachable from the trigger;
- a reference to a secret that does not exist in the target environment.

The editor runs the same checks in the browser, so the push button is disabled
before the API has to say no.

```bash
trazium push --dry-run    # print the hash, upload nothing
```
