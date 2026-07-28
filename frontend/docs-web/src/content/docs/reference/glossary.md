---
title: Glossary
description: The words this product uses, and what they mean precisely.
---

**Actor** — who or what caused an event: a person, a node, a provider, a
trigger, or the runtime. Every state transition carries one.

**Canonical form** — the deterministic byte sequence a definition or event
hashes over. Keys sort, numbers normalise, strings become NFC, insignificant
whitespace does not survive. Two files that differ only in formatting have the
same canonical form.

**Chain** — the append-only sequence of events for a run, where each event is
hashed over its canonical form and its predecessor's hash.

**Chain head** — the latest event hash for a run, written in the same
transaction as the event it points at.

**Content addressing** — identifying something by the hash of its content rather
than by a name. A definition *is* its hash.

**Definition** — an immutable, content-addressed version of a workflow or
policy. Pushing the same content twice is a no-op.

**Divergence** — the first sequence number where a recomputed hash disagrees
with the stored one. What `verify` reports when something has been altered.

**Environment** — a named pointer (`prod`, `staging`, `dev`) to a definition
hash. Not a copy and not a branch.

**Event** — one immutable record in a run's chain.

**Fold** — deriving state by replaying events in order. Run state is a fold, not
a stored column.

**Golden vectors** — input documents paired with their expected canonical bytes
and hash, run against every implementation of the canonicaliser in CI, so two
implementations cannot drift apart silently.

**Harness** — the constraints around an agent: which tools it may call, argument
schemas validated before the tool runs, output guards, stop conditions. A
different harness is a different definition hash. *(Planned.)*

**Idempotent** — safe to repeat. `push` is idempotent by hash; a node type is
idempotent if re-executing it after a resume is safe.

**Payload** — the body of an event. Above a size threshold it lives in
content-addressed object storage and the event carries its hash.

**Promote** — move an environment's pointer to a definition hash. Recorded as
`ref.updated` with the actor.

**Ref** — see *Environment*.

**Replay** — relaunching a run from a specific step with the state it had at
that sequence number.

**Run** — one execution of one definition, from trigger to terminal state.

**Scope** — what a token may do: `read`, `write`, `deploy`, `admin`.

**Seq** — an event's position in its run's chain. What `verify` names when it
finds a divergence.

**Tenant** — an organisation. Isolation is enforced by row-level security below
the application, not by application code.

**verify** — walk a run's chain, recompute every hash, and report `ok` or the
first divergence. CI-friendly exit codes.
