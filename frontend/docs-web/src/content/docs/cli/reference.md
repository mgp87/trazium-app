---
title: CLI reference
description: Every trazium command, its flags and its exit codes.
---

The CLI is a single static binary that talks to `/v1` with a token. There is no
privileged path: every command below is a request your own scripts could make.

Commands marked **Planned** are specified but not yet shippable, so you can
design against them without being surprised by them.

## Install

```bash
curl -fsSL https://github.com/Trazium/trazium-app/releases/latest/download/trazium-x86_64-unknown-linux-gnu.tar.gz \
  | tar xz -C /usr/local/bin
```

macOS: `aarch64-apple-darwin` or `x86_64-apple-darwin`. Each archive ships a
`.sha256` beside it.

## Configuration

`~/.trazium/config.json`, written at mode `600` by `trazium login`.

`TRAZIUM_TOKEN` and `TRAZIUM_API` override the file when set, so CI reads its
credential from its own secret store and never writes one to disk.

## Exit codes

| Code | Meaning |
| --- | --- |
| `0` | What was asked for happened |
| `1` | It did not — a file that will not validate, a rejected request, a run whose chain diverges |
| `2` | The arguments were not usable (clap's usage error) |

## `trazium login`

Stores a token for this machine, after checking that it works.

```bash
trazium login --token trz_api_9f3a…            # against the default API
trazium login --token trz_api_9f3a… --api https://api.trazium.com
TRAZIUM_TOKEN=trz_api_9f3a… trazium login      # reads the token from the environment
```

A pipeline does not need this: set `TRAZIUM_TOKEN` and every other command
works.

## `trazium whoami`

Which organisation this token belongs to, and what it may do.

```bash
trazium whoami
# Acme Talent (acme) — scopes: read, write, deploy
```

## `trazium validate`

The server's own parser and rules, against files on disk. **No network, no
token, no account** — which is what makes it the natural pre-push hook.

```bash
trazium validate workflows/*.yaml
```

One line per file, with the hash that file would be stored as:

```
ok    workflows/screening.yaml  9f3ac21b77de44107b1c…  screening
```

Exits `1` if any file fails, and says which and why — an unknown node type, an
edge pointing at a node that does not exist, more than one trigger, a node
unreachable from the trigger, or YAML that will not parse, with its line.

## `trazium push`

Canonicalises and uploads definitions. Idempotent by hash: pushing an unchanged
file is not a new version.

```bash
trazium push workflows/*.yaml
```

Every file or none of them — each is validated locally before anything is sent,
so a set where the third file is broken does not leave two of them pushed.

Prints the stored hash, the definition's name and the file it came from. If the
hash the server stored ever differs from the hash this build computes for the
same file, `push` refuses loudly rather than leaving you with two versions of
one definition.

Requires `write`.

## `trazium promote`

Moves an environment pointer to a version.

```bash
trazium promote screening --env prod --def workflows/screening.yaml   # by path
trazium promote screening --env prod --def 9f3ac21b77de44107b1c…      # by hash
```

`--def` takes a hash or a path; given a path it hashes the file locally, so a
pipeline that just pushed does not have to scrape the previous step's output.

Promoting the version that is already live changes nothing and records nothing.
A rollback is this same command pointed at the older hash, recorded exactly like
the deploy it undoes.

Requires `deploy`.

## `trazium verify`

Walks a run's chain, recomputes every hash, and rehashes the bytes each event's
payload points at.

```bash
trazium verify <run_id>
```

```
run 0f0e…  chain head 6e46dd10defc
  ok    chain.walk       1000 events recompute from the first forward
  ok    payload.rehash   1000 payloads match their hash
```

Exit `1` names the first divergence with its `seq`. The two checks are separate
because they catch different things: a row edited in the database breaks the
walk, while a payload rewritten in object storage leaves the chain intact and
only fails the rehash.

Requires `read`.

## `trazium dash`

What is live, who moved it, and whether the record still adds up.

```bash
trazium dash
```

| Key | Does |
| --- | --- |
| `↑` `↓` / `k` `j` | Select a version; the pipeline highlights where that hash is live |
| `v` | Verify the promotion history |
| `r` | Refresh |
| `q` | Quit |

Composed entirely from `/v1/me`, `/v1/environments`, `/v1/refs`,
`/v1/definitions` and the events endpoint — no endpoint exists for this screen.

## `trazium runs`

:::note[Planned]
Listing and following executions. Arrives with the runtime.
:::

```bash
trazium runs --watch
trazium runs --workflow screening --env prod --state failed
```

## `trazium secrets`

:::note[Planned]
Write-only. A read returns metadata, never a value.
:::

```bash
trazium secrets list
trazium secrets set slack_bot_token
```

## `trazium export`

:::note[Planned]
Writes `events.jsonl`, `payloads/` and `manifest.json` — the evidence bundle an
auditor can check without running Trazium.
:::

```bash
trazium export <run_id> --out ./evidence/
```

## Planned flags

`--json` on every command, `--org <slug>` to select an organisation, `--dry-run`
on `push`, a Homebrew tap and shell completions.
