---
title: Definitions and refs
description: Content addressing, environments as pointers, and why promotion can be blocked.
---

## A workflow is a hash

A definition is identified by the hash of its canonical form. Two YAML files
that differ only in formatting produce the same definition. Insertion is
idempotent by hash, so `push` is safe to run repeatedly.

## An environment is a pointer

`prod`, `staging` and `dev` are `refs`: named pointers to a definition hash.

```
$ trazium promote recruiting-screen --env prod
  ref prod  8c04…71fe → b41f…9d2a
  event ref.updated  actor user:you
```

Moving a pointer is an event carrying who moved it, when, and what it moved
from. Rolling back is moving it again — there is no separate rollback path and
no separate rollback record.

## Promotion can be refused

Promotion is blocked when a definition references a secret that does not exist
in the target environment. A broken deploy is a rejected push, not a failed run
discovered at three in the morning.

## Positions are part of the definition

The visual editor stores node coordinates inside the definition. Moving a node
on the canvas therefore changes the hash. This is deliberate: the definition is
what the system executed *and* what a reviewer looked at, and those should not
be able to disagree.

## Policies and harness

:::note[Planned]
Policies and the agent harness are phase-2 surfaces.
:::

Policies are themselves content-addressed definitions — budget, allowed tools,
approval triggers, deny patterns — evaluated by an auditable Rust evaluator,
bound by ref, and merged org → environment → workflow with "most restrictive
wins".

The agent harness is a block inside an agent node: tool allowlist with per-tool
argument schemas validated *before* the tool runs, output guards, retry policy
and stop conditions. A different harness is a different definition hash, so the
run pins exactly which one governed it.
