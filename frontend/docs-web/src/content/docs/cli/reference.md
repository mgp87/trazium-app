---
title: CLI reference
description: Every trazium command, its flags and its exit codes.
---

:::caution[Status]
The Rust core is in development ahead of the 4 November 2026 launch. Pages are
marked **Planned** where the surface is specified but not yet shippable, so you
can design against it without being surprised by it.
:::

Configuration lives in `~/.trazium/`. Every command accepts `--json` for
machine-readable output and `--org <slug>` to select an organisation.

## `trazium login`

Opens a browser to authenticate and stores a scoped token.

```bash
trazium login
trazium login --token trz_live_…    # non-interactive, for CI
```

## `trazium push`

Canonicalises and uploads definitions. Idempotent by hash.

```bash
trazium push                        # defaults to ./**/*.yaml
trazium push workflows/*.yaml
trazium push --dry-run              # print the hash without uploading
```

| Flag | Meaning |
| --- | --- |
| `--dry-run` | Compute and print hashes; upload nothing |
| `--json` | Emit `{name, hash, created}` per definition |

## `trazium promote`

Moves an environment pointer to a definition hash.

```bash
trazium promote my-workflow --env prod
trazium promote my-workflow --env prod --hash b41f…9d2a
```

Refused when the definition references a secret that does not exist in the
target environment.

## `trazium runs`

Lists runs, or follows them.

```bash
trazium runs
trazium runs --watch
trazium runs --workflow recruiting-screen --env prod --state failed
```

## `trazium verify`

Walks a run's chain and recomputes every hash.

```bash
trazium verify <run_id>
trazium verify <run_id> --json
```

| Exit code | Meaning |
| --- | --- |
| `0` | Every check passed |
| `1` | A check failed; the first divergence is named with its `seq` |
| `2` | The run could not be read (not found, or no permission) |

## `trazium secrets`

Write-only. A read returns metadata, never a value.

```bash
trazium secrets list
trazium secrets set slack_bot_token
trazium secrets rm legacy_crm_token
```

## `trazium export`

:::note[Planned]
:::

```bash
trazium export <run_id> --out ./evidence/
```

Writes `events.jsonl`, `payloads/` and `manifest.json`.
