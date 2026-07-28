---
title: Installation
description: Install the CLI, authenticate, and know where configuration lives.
---

:::caution[Status]
The Rust core is in development. Pages and sections marked **Planned** are
specified but not yet shippable.
:::

## The CLI

macOS and Linux binaries are published on GitHub Releases.

```bash
curl -fsSL https://trazium.dev/install.sh | sh
trazium --version
```

A Homebrew tap follows. Windows is not a target for launch; use WSL.

## Authenticate

```bash
trazium login
```

This opens a browser, and on success writes a scoped token to `~/.trazium/`.
For CI, skip the browser and pass a token directly:

```bash
trazium login --token "$TRAZIUM_TOKEN"
```

Issue that token from the application under **API tokens**, with the narrowest
scope that does the job — `read` for a verification step, `deploy` only where a
pipeline actually moves a pointer. See [Tenancy and access](/concepts/tenancy/).

## Where things live

| Path | What |
| --- | --- |
| `~/.trazium/config.toml` | Selected organisation, default environment, API host |
| `~/.trazium/credentials` | Token store, `0600` |

Both are per-user. Nothing about a workflow lives here — definitions live in
your repository, which is the point.

## Verify the install

```bash
trazium runs --limit 1
```

An empty list is a success: it means you authenticated and the organisation
resolved. An authentication problem exits `2`, not `1` — see the
[CLI reference](/cli/reference/).
