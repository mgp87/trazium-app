---
title: What is Trazium
description: The problem Trazium solves, the mechanism it uses, and what it deliberately does not do.
---

AI workflows in production are black boxes. When one fails — or when an auditor
asks why the system rejected a candidate — there is usually no reproducible
answer: not the exact version that ran, not the prompt, not the agent's
decision, not who supervised it.

Trazium makes that answer exist by construction.

## The mechanism

**The log is the source of truth.** Run state is a fold over an append-only,
hash-chained event log, not a mutable row:

```
event_hash = blake3( canon(event) || prev_hash )
```

The application role holds no `UPDATE` and no `DELETE` on the events table.
Alter one bit and `verify` reports the exact `seq`.

**Definitions are content-addressed.** A workflow or policy *is* its hash.
"Production" is a pointer (a `ref`) to a hash; deploying moves the pointer, and
who moved it is itself an event.

**Human oversight is evidence.** Per-step approval, live intervention and a
hierarchical kill switch — the EU AI Act Article 14 taxonomy — are recorded as
events, carrying the actor and the reason.

**Everything as code.** Workflows, policies, harness, boundaries, risk register,
evals and alert rules are all YAML: canonicalised, hashed, pushed, promoted.

## What YAML is, and what it is not

YAML is the versionable source of truth — the artefact you review in a pull
request and keep in git. Internally it is always transformed: to JSON/JSONB in
Postgres and to Rust structs in the core, for type safety. The visual editor in
the application edits the same definition and shows you the YAML it produces.

## Deliberate non-goals

- No inference resale. Model calls always use your own provider keys.
- No importers for n8n, Flowise or Make. Migration is done by hand, with an
  honest gap report.
- No Redis and no Kubernetes. One image, one Postgres, one bucket.

## Licensing

The core is proprietary. The standalone verifier ships Apache-2.0, under 500
lines, with no dependency on the core — evidence you can only check by asking
the vendor is not evidence.
