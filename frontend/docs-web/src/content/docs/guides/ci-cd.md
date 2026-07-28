---
title: Workflows in CI
description: Push and promote on merge, and fail a build on tampered evidence.
---

The CLI is the integration path. Everything below is `trazium` plus whatever
runner you already use.

## Push and promote on merge

```yaml
name: Deploy workflows

on:
  push:
    branches: [main]

jobs:
  deploy:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4

      - name: Install Trazium
        run: curl -fsSL https://trazium.dev/install.sh | sh

      - name: Authenticate
        run: trazium login --token "$TRAZIUM_TOKEN"
        env:
          TRAZIUM_TOKEN: ${{ secrets.TRAZIUM_TOKEN }}

      - name: Push definitions
        run: trazium push 'workflows/*.yaml' --json

      - name: Promote to production
        run: trazium promote recruiting-screen --env prod
```

The token needs `write` and `deploy`, and nothing else.

## Show the hash on a pull request

Because a definition is the hash of its canonical form, you can tell a reviewer
whether a change is real before it merges:

```yaml
      - name: What would this push?
        run: trazium push 'workflows/*.yaml' --dry-run --json
```

A formatting-only change prints the hash the environment already points at,
which is the honest answer to "does this need a deploy?".

## Verify evidence in a pipeline

`verify` exits non-zero on divergence, so it drops into a build unchanged:

```yaml
      - name: Verify run evidence
        run: trazium verify "$RUN_ID"
        env:
          RUN_ID: ${{ inputs.run_id }}
```

Exit `1` means a stored hash no longer matches its recomputed value, at a named
sequence number. That is a security event, not a flaky test — fail the build and
investigate.

## A nightly evidence check

```yaml
on:
  schedule:
    - cron: '0 6 * * *'

jobs:
  audit:
    runs-on: ubuntu-latest
    steps:
      - run: |
          trazium runs --env prod --since 24h --json \
            | jq -r '.[].id' \
            | xargs -I{} trazium verify {}
```

Any divergence fails the job. Cheap to run, and it means tampering is found in
hours rather than at audit time.

:::note[Planned]
An official packaged GitHub Action, so the install and auth steps collapse into
one `uses:` line.
:::
