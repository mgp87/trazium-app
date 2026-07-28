---
title: Application guide
description: Run timelines, evidence, approvals, secrets and the definition editor.
---

The application at [trazium.app](https://trazium.app/login) is not privileged:
it holds no write path the API does not expose. It exists because a timeline is
easier to read than a JSONL file, and because an auditor should not need a
terminal.

## Overview

The summary line across the top is the register's own: runs and failures in the
last 24 hours, approvals waiting, chains verified, divergences found, and spend.
Anything that needs attention — a run whose chain no longer verifies — is
listed before anything else.

## Runs and the evidence path

A run has three views:

- **Timeline** — the chain drawn as entries hanging off a copper spine. Select
  an entry to read its payload.
- **Raw events** — the event table as stored: `seq`, `event_type`, `actor`,
  `prev_hash`, `event_hash`. A divergent row shows the recomputed hash beneath
  the stored one.
- **Verification** — the five checks and the exit code.

Payloads above the inline threshold live in object storage and are fetched on
demand through signed URLs.

## Approvals

The approvals inbox lists runs parked for a decision, oldest first, with enough
of the payload to decide without opening the run. A reason is mandatory: it is
written to the chain with your name, and the approve and deny buttons stay
disabled until you give one.

## Secrets

Write-only, in the interface as well as in the API. The list shows name, kind,
provider, which definitions reference it and when it was last used. There is no
reveal control to find, because there is no endpoint behind one.

## The definition editor

:::note[Planned]
The definition editor ships after launch. Launch is CLI and YAML first; the
editor edits the same definition and shows the YAML it produces.
:::

The editor edits a definition and shows you the YAML it produces, with the
definition hash updating live as you work. Because node positions are part of
the definition, dragging a node changes the hash — the canvas and the artefact
cannot drift apart.

- **Add a node** — press `⌘K` (or `Ctrl-K`), or drag from the rail. Search
  matches labels, node types and capabilities, so "vector", "curl" and "approval"
  all find what you expect.
- **Inspector** — the fields for each node type, including secret references
  which autocomplete against the secrets that actually exist.
- **Validation** — a definition needs exactly one trigger, no unreachable
  nodes, and no reference to a secret that does not exist. Push stays disabled
  until it is valid, which is the same rule the API enforces.

## Languages

The application is available in English and Spanish. The locale is in the path
(`/es/…`), so a link you paste keeps the language you were reading in.
