# GitOps for governed workflows

The copy-paste version of [Workflows in CI](https://trazium.dev/guides/ci-cd/).
Your workflows are files in your repository; this turns that into a deployment
you can hand to an auditor.

```
workflows/screening.yaml            the definition
tests.yaml                          a test suite: cassettes and faults
.github/workflows/trazium.yml       validate + test on PR, deploy on merge
```

The CLI arrives via `Trazium/trazium-app/actions/setup@v1`, which
downloads the release for the runner it is on and checks it against the
checksum published beside it — so there is no vendored installer in your
repository to go stale.

## Set it up

1. Copy `workflows/` and `.github/` into your repository.
2. Add a repository secret `TRAZIUM_TOKEN` with the `write`, `deploy` and `read`
   scopes. Not `admin` — that token can mint other tokens, and a pipeline has no
   reason to.
3. Change `screening` in the promote step to your workflow's slug.

That is the setup. The next pull request validates, and the next merge deploys.

## What each step buys you

**Validate on the pull request** runs the server's own parser and rules against
the files on disk — no network, no token, no account. A definition the API would
reject fails on the pull request rather than at deploy time. Run the same
command as a pre-push hook and it usually fails before that:

```bash
echo 'trazium validate workflows/*.yaml' > .git/hooks/pre-push
chmod +x .git/hooks/pre-push
```

**Push** is idempotent by hash. Two files that differ only in formatting are one
version, so a reformatting commit deploys nothing and a real change is visible
as a new hash on the pull request.

**Promote** moves a pointer. Nothing is copied or rebuilt, promoting what is
already live records nothing, and a rollback is the same command aimed at the
older hash:

```bash
trazium promote screening --env prod --def 9f3ac21b77de44107b1c…
```

## Afterwards

Every promotion is an event on a chain, so "who moved production, and when" is
evidence rather than a table somebody could edit:

```bash
trazium dash          # what is live, who moved it; press v to verify the record
trazium verify <run>  # exits 1 on divergence, naming the exact seq
```

`trazium verify` in a scheduled job is a cheap tamper alarm: it fails the build
the day a stored hash stops recomputing, instead of at audit time.

## Editor support

The definition schema is published, so a YAML language server gives completion
and inline errors for the node types and their fields:

```yaml
# yaml-language-server: $schema=https://api.trazium.com/v1/schema/workflow-v1.json
version: 1
name: screening
```

The schema is generated from the same Rust types the server validates with, so
it cannot drift from what a push will accept.

## The action

`Trazium/trazium-app/actions/setup@v1` is a composite action — it downloads a
file, checks its hash, and puts it on `PATH`. There is no `node_modules` behind
it, because three lines of shell do not need a supply chain.

| Input | |
|---|---|
| `version` | Release tag, e.g. `v0.1.0`. Defaults to `latest`. Pin it if you want next month's run to behave like this month's. |
| `api` | API base URL. Only set it if you are not on `api.trazium.com`. |
| `token` | A `write` + `deploy` + `read` token. Leave it unset on pull-request jobs — `validate` needs no account. |

It outputs `version`, the tag it actually installed, which is worth recording
when you run `latest`.

The token is masked before it is exported and never written to disk: the CLI
reads `TRAZIUM_TOKEN` from the environment and the environment outranks the
config file, so there is no login step and nothing for a later step in the same
job to pick up.

Linux x86_64 and macOS on both architectures. A runner outside that list is
told so by name rather than failing on a 404 three steps later.
