---
title: Quickstart
description: Log in, push a definition, promote it, watch a run and verify it.
---

:::caution[Status]
The Rust core is in development ahead of the 4 November 2026 launch. Pages are
marked **Planned** where the surface is specified but not yet shippable, so you
can design against it without being surprised by it.
:::

## Install

```bash
# macOS and Linux binaries are published on GitHub Releases
curl -fsSL https://trazium.dev/install.sh | sh
trazium --version
```

Configuration lives in `~/.trazium/`.

## The working loop

```bash
trazium login
trazium push                      # glob of YAMLs → definitions (immutable hash)
trazium promote my-workflow --env prod
trazium runs --watch
trazium verify <run_id>           # CI-friendly exit codes
```

## Your first definition

```yaml
version: 1
name: recruiting-screen
nodes:
  - id: inbound
    type: trigger.webhook
    config:
      path: /hooks/applications
      hmac: true
  - id: screen
    type: model.agent
    config:
      provider: anthropic
      model: claude-sonnet-5
      max_iterations: 6
      budget_usd: 0.5
  - id: approve
    type: approval
    config:
      assignee: recruiting@example.com
      question: Reject this candidate?
edges:
  - { from: inbound, to: screen }
  - { from: screen, to: approve }
```

Push it:

```bash
$ trazium push recruiting-screen.yaml
  definition b41f…9d2a  created
```

The hash is over the *canonical form*, so reindenting the file does not create
a new definition. Pushing the same content twice is a no-op.

Point production at it:

```bash
$ trazium promote recruiting-screen --env prod
  ref prod  8c04…71fe → b41f…9d2a
  event ref.updated  actor user:you
```

## Verify in CI

`verify` exits non-zero on divergence, so it drops into a pipeline unchanged:

```yaml
- name: Verify run evidence
  run: trazium verify ${{ env.RUN_ID }}
```
