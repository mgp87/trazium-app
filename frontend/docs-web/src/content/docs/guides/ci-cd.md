---
title: Workflows in CI
description: Validate on every pull request, push and promote on merge, and fail a build on tampered evidence.
---

Your workflows are files in your repository. This page turns that into a
deployment: reviewed on the pull request, pushed on merge, promoted by a
pointer, and verifiable afterwards by anyone who asks.

Everything below is the `trazium` binary and whatever runner you already use.
There is no packaged Action yet and you do not need one — the CLI is a single
static binary and the API it calls is the same one your own scripts can call.

Copy-paste version of this page: [`examples/gitops`](https://github.com/Trazium/trazium-app/tree/main/examples/gitops).

## Before you start

You need an API token with the scopes the pipeline actually uses:

| Step | Scope |
| --- | --- |
| `validate` | none — it never leaves the machine |
| `push` | `write` |
| `promote` | `deploy` |
| `verify` | `read` |

Ask for a token with `write`, `deploy` and `read`. Do not use an `admin` token
in CI: it can mint other tokens, and a pipeline has no reason to.

Store it as a repository secret called `TRAZIUM_TOKEN`. The CLI reads
`TRAZIUM_TOKEN` and `TRAZIUM_API` from the environment in preference to any
config file, so a runner never writes a credential to disk.

## Install the CLI

```bash
curl -fsSL https://github.com/Trazium/trazium-app/releases/latest/download/trazium-x86_64-unknown-linux-gnu.tar.gz \
  | tar xz -C /usr/local/bin
trazium --version
```

macOS: swap the target for `aarch64-apple-darwin` or `x86_64-apple-darwin`.
Every archive ships a `.sha256` beside it.

## Validate on every pull request

This is the step that pays for itself. `validate` runs the server's own parser
and the server's own rules against the files on disk — **no network, no token,
no account** — so a definition that the API would reject fails on the pull
request instead of at deploy time.

```yaml
name: Workflows

on: [pull_request]

jobs:
  validate:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - name: Install Trazium
        run: |
          curl -fsSL https://github.com/Trazium/trazium-app/releases/latest/download/trazium-x86_64-unknown-linux-gnu.tar.gz \
            | tar xz -C /usr/local/bin
      - name: Validate definitions
        run: trazium validate workflows/*.yaml
```

The output is one line per file with its hash, which is also how a reviewer
tells a real change from a reformatting:

```
ok    workflows/screening.yaml  9f3ac21b77de44107b1c…  screening
```

If the hash in that line is the hash production already points at, the change
is cosmetic and needs no deploy.

Run the same command as a pre-push hook and the pull request rarely sees a
failure at all:

```bash
echo 'trazium validate workflows/*.yaml' > .git/hooks/pre-push
chmod +x .git/hooks/pre-push
```

## Push and promote on merge

```yaml
name: Deploy workflows

on:
  push:
    branches: [main]

jobs:
  deploy:
    runs-on: ubuntu-latest
    env:
      TRAZIUM_TOKEN: ${{ secrets.TRAZIUM_TOKEN }}
      TRAZIUM_API: https://api.trazium.com
    steps:
      - uses: actions/checkout@v4

      - name: Install Trazium
        run: |
          curl -fsSL https://github.com/Trazium/trazium-app/releases/latest/download/trazium-x86_64-unknown-linux-gnu.tar.gz \
            | tar xz -C /usr/local/bin

      - name: Push definitions
        run: trazium push workflows/*.yaml

      - name: Promote to production
        run: trazium promote screening --env prod --def workflows/screening.yaml
```

Two things worth knowing about that last line:

`--def` takes a hash **or a path**. Given a path it hashes the file locally and
promotes that version, so the job does not have to scrape the hash out of the
previous step's output.

Promoting a version that is already live changes nothing and records nothing.
A pipeline that runs on every merge does not fill your promotion history with
noise, so you can promote unconditionally.

## Roll back

A rollback is a promotion pointed backwards. There is nothing to rebuild,
because the old definition was never deleted:

```bash
trazium promote screening --env prod --def 9f3ac21b77de44107b1c…
```

It is recorded exactly like the deploy it undoes — same event, same chain, same
actor and timestamp.

## Verify evidence in a pipeline

`verify` exits non-zero on divergence, so it drops into a build unchanged:

```yaml
      - name: Verify the run
        run: trazium verify "$RUN_ID"
        env:
          RUN_ID: ${{ inputs.run_id }}
```

Exit `1` means a stored hash no longer matches its recomputed value, at a named
sequence number, or that the bytes a step's payload points at are not the bytes
it names. Either is a security event, not a flaky test — fail the build and
investigate.

The same command verifies your promotion history: every `ref.updated` is on a
chain of its own, so "who moved production, and when" is evidence rather than a
table somebody could edit.

## See what is live

```bash
trazium dash
```

Which version is in which environment, who moved it and when, and — press `v` —
whether the record still recomputes. It reads the same `/v1` endpoints listed
above and nothing else.

:::note[Planned]
`--json` on every command, `trazium runs` for listing and watching executions, a
nightly evidence sweep built on it, a Homebrew tap, shell completions, and an
official packaged GitHub Action that collapses install and auth into one
`uses:` line.
:::
