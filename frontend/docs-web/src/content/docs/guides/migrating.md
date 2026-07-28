---
title: Migrating from another engine
description: Converting an n8n, Flowise or Make export into a Trazium definition, and reading the gap report honestly.
---

:::note[Planned]
The converter is specified and not yet shippable. Migration today is done by
hand, with us alongside you.
:::

n8n, Flowise and Make all export JSON. Trazium reads that JSON and emits a
workflow definition — the YAML you would have written, plus a report of what it
could not carry.

## The number that matters is not 100

The converter targets **around 80% of a typical workflow**, and that is the
honest ceiling rather than a first-release caveat. The remaining fifth is not a
gap we intend to close, because it mostly should not be closed automatically:

- **Credentials never convert.** An export references a credential by id; the
  value lives in the other platform's vault. Every one becomes a
  `{{secrets.name}}` reference you create deliberately. A migration that
  silently carried credentials across would be the wrong tool.
- **Inline code changes runtime.** n8n Function nodes assume n8n's helpers and
  globals. The body is carried over verbatim into a `code.custom` node and
  flagged, because a transform that looks converted but calls a helper that no
  longer exists is worse than one that is clearly marked.
- **Node types without an equivalent** are carried as a placeholder with the
  original type and configuration preserved, so nothing is lost, but the run
  will refuse to execute until you replace it.
- **Expression dialects differ.** Simple field references convert; anything
  involving the source platform's helper functions is preserved as text and
  flagged.

## Running it

```bash
trazium migrate n8n ./export.json --out ./workflows/
```

```
Reading export.json — 1 workflow, 14 nodes

  ✓ 11 nodes converted
  ⚠  2 nodes need attention
  ✖  1 node has no equivalent

  → workflows/lead-routing.yaml
  → workflows/lead-routing.report.md
```

Two files come out, and the report is the important one.

| Flag | Meaning | What to do |
| --- | --- | --- |
| `converted` | Mapped cleanly | Review it like any diff |
| `needs_secret` | A credential reference was replaced by a secret name | Create the secret, then promote |
| `needs_review` | Carried over, semantics not guaranteed | Read it; usually inline code or an expression |
| `unsupported` | No equivalent node type | Replace it, or tell us what it was |

## What the report looks like

```markdown
## lead-routing — 11/14 converted

### Needs a secret
- `http_1` → `{{secrets.crm_api_key}}` (was credential `crmApi#4`)

### Needs review
- `fn_normalise` → `code.custom` (javascript)
  Body carried verbatim. Calls `$items()`, which does not exist here.

### Unsupported
- `n8n-nodes-base.spreadsheetFile`
  No equivalent. Nearest: `connection.sheets`, or read the file with
  `connection.s3` and parse it in a code node.
```

## Why this is the honest design

A converter that reported 100% would be claiming it understood semantics it
cannot see: what a credential actually grants, whether a helper has a local
equivalent, whether a retry policy meant the same thing on the other engine.

Trazium's whole argument is that a record should be checkable rather than
trusted. A migration tool that hid its uncertainty would undercut that on the
first day of a customer's use.

So the converter is deliberately loud. It converts what it can prove, preserves
what it cannot, and hands you a list. Concierge migration — us doing it with you
— stays available for the ones where the list is long.

## After converting

1. Read the YAML. It is the artefact you will commit, so it should read like
   something you wrote.
2. Create the secrets the report names.
3. `trazium push --dry-run` to see the definition hash without uploading.
4. Push, promote to a low environment, and run it against real input before it
   goes anywhere near production.

The first run produces a chain you can verify, which is usually the moment the
difference from the previous engine becomes concrete.
