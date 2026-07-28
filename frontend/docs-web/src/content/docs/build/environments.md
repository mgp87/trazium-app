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


## However many you have, in whatever order

Environments are configured per organisation, not fixed by us. Three is a habit;
seven is common in regulated shops, and nothing in the model cares:

```
draft → dev → qa → staging → uat → preprod → prod
```

You create each stage, name it, give it credentials, and set where it sits in
the order. Reordering the ladder changes what the **Promote** button does,
because the target is always the next stage in your order that does not already
hold this hash — never a stage we picked.

Two stages must exist and cannot be deleted:

- **`draft`**, because a definition has to start somewhere that holds no
  pointer. Every workflow starts here.
- **`prod`**, because promotion has to end somewhere.

Neither is forced into use. A definition can sit in draft indefinitely, and a
team that promotes straight from draft to production has a valid two-rung
ladder. What is refused is a ladder with no beginning or no end.

| Kind | Behaviour |
| --- | --- |
| `draft` | The editor's working copy. Never a promotion target |
| `standard` | Promote freely |
| `protected` | Promotion asks for confirmation and a mandatory reason |

Mark `preprod` and `prod` protected and the reason lands in the chain next to
the actor, which is the record an auditor asks for when they want to know why
something shipped.

Manage all of this under **Environments** in the application, or in
`trazium.yaml` if you would rather it were reviewed like everything else.

## Seeing the whole pipeline at once

The editor's **Pipeline** tab lists every stage in promotion order, showing what
each holds, how many promotions behind it is, and who moved it last. The
workflow list shows the same thing compressed to a single strip, so "how far has
this one actually gone?" is answerable without opening anything.

A stage that has never been promoted to is shown as empty rather than hidden.
Gaps in a pipeline are information.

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
