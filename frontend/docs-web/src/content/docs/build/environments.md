---
title: Environments and promotion
description: Refs as pointers, what promotion records, and how to roll back.
---

## An environment is a pointer

`prod`, `staging` and `dev` are **refs**: named pointers to a definition hash.
They are not copies, and they are not branches.

```bash
$ trazium promote recruiting-screen --env prod
  ref prod  8c04…71fe → b41f…9d2a
  event ref.updated  actor user:you
```

Moving a pointer emits `ref.updated` carrying who moved it, when, and what it
moved from. That event is in the same chain as everything else.

## Rolling back

Move it again:

```bash
trazium promote recruiting-screen --env prod --hash 8c04…71fe
```

There is no separate rollback path and no separate rollback record. A rollback
is a promotion whose target happens to be older, and it is recorded identically
— which means "who rolled us back, and when" is answerable.

## Inspecting

```bash
trazium refs                          # current pointers per environment
trazium refs history --env prod       # every move, with actor and reason
```

## Promotion can be refused

- The definition references a secret that does not exist in the target.
- The definition fails validation.
- The ref moved underneath you since you read it, which returns `409`.

## A recommended shape

Three environments is a habit, not a requirement. What matters is that the same
definition hash travels between them: you promote the artefact you tested, not a
rebuild of it.

```
dev       → whatever you are working on
staging   → the hash you are about to ship
prod      → the hash you shipped
```

Because the hash is the identity, "is staging the same as prod?" is a string
comparison rather than a diff.

:::note[Planned]
Diffing two definition hashes in the application, so you can see what actually
changed before you move a pointer.
:::
