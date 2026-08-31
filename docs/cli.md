# CLI reference

```bash
trazium <command>
```

Ten commands. Every one of them is the API doing the same thing, so anything
here can be done from a pipeline with `curl` and anything in the
[API](api.md) can be done from here.

<!-- commands:begin — checked against the binary by crates/api/tests/docs.rs -->

| Command | What it does |
|---|---|
| `login` | Store a token for this machine, after proving it works. |
| `whoami` | Which organisation this token belongs to, and what it may do. |
| `validate` | Check definitions with no network, no token and no account. |
| `push` | Upload definitions. Every file, or none of them. |
| `promote` | Point an environment at a version. |
| `secrets` | Store a secret, read from stdin. |
| `runs` | What has executed, newest first. `--watch` keeps it current. |
| `logs` | One run, step by step. |
| `diff` | What changed between two versions. |
| `policy` | Bind a policy to a workflow, or change it. |
| `export` | A run's evidence: JSONL to stdout, or a bundle to a file. |
| `pause` · `resume` · `kill` | Stop a run without ending it, let it carry on, or stop it for good. |
| `test` · `cassettes` | Replay a recording and check it still matches; list recordings. |
| `stop` · `release` · `stopped` | The emergency brake, for a workflow, an environment or the whole organisation. |
| `completions` | A completion script for your shell. |
| `replay` | Run it again from the step that broke. |
| `dash` | What is live, who moved it, and whether the record still adds up. |
| `verify` | Recompute a run's chain. Exits 1 if it diverges. |

<!-- commands:end -->

Exit codes: **0** ok, **1** refused or diverged. That is the whole contract, so
a pipeline needs no parser.

---

## login

```bash
trazium login --token trz_api_9f3a_…
trazium login --api https://api.example.com     # a self-hosted deployment
TRAZIUM_TOKEN=trz_api_… trazium login           # from the environment
```

The token is checked before it is stored, so a typo fails here rather than
three commands later. It lands in the config directory for your platform.

## whoami

```bash
trazium whoami
# Acme (acme) — scopes: read, write, deploy
```

A key holds scopes; a person holds a role. Saying which is which answers half
of "why can I not do this?".

## validate

```bash
trazium validate workflows/*.yaml
# ok    workflows/screening.yaml   6d269374b8e89d00…  screening
# ok    workflows/onboarding.yaml  9f3ac21b77de4410…  onboarding
```

The hash is the definition's identity — the same file gives the same one on
any machine, because it is a hash of the canonical form rather than of the
bytes you saved.

No network, no token, no account. This is the pre-commit hook and the first
thing a pipeline runs.

A broken file stops the batch and says which one:

```bash
trazium validate workflows/*.yaml
# trazium: onboarding.yaml: unknown node type `made.up` — 1 of 2 refused
```

## push

```bash
trazium push workflows/*.yaml
# 6d269374b8e89d00…  screening   workflows/screening.yaml
# 9f3ac21b77de4410…  onboarding  workflows/onboarding.yaml
```

Each line is the version, the workflow and the file it came from. The CLI
hashes the file before sending and compares that against what the server
stored: if two builds ever disagree about a definition's identity, you hear it
here rather than finding two versions of one workflow in your history.

All or nothing: a broken file in the set stops the whole set, because half a
deployment is worse than none.

Idempotent by content. Pushing the same file twice is quiet and lands on the
same version — so a pipeline that runs on every commit does not fill the
version list with copies.

## promote

```bash
trazium promote screening --env prod --def screening.yaml
# screening @ prod: 9f3ac21b77de -> 6d269374b8e8

trazium promote screening --env prod --def 6d269374b8e89d00…   # by hash
```

`--def` takes a file or a hash. A pipeline that just pushed a file should not
have to scrape the previous command's output for its hash.

Promoting what is already live is quiet. Promoting a definition that names a
secret the environment does not have is refused, naming the secret.

## secrets

```bash
echo -n "sk-live-…" | trazium secrets set anthropic_key --env prod
# anthropic_key set in prod
```

The value comes from stdin, so it never lands in shell history or a process
listing. Setting an existing name rotates it.

## runs

```bash
trazium runs
trazium runs --workflow screening --state failed
trazium runs --watch                              # and keep it current
```

```
019402f1-…  completed   screening          prod       412ms  6d269374b8e8
019402f0-…  failed      screening          prod      1200ms  6d269374b8e8
```

`--watch` is the one you leave open on a second monitor while a deploy goes
out:

```
  watching  screening   1 in flight
┌  in flight  ────────────────────────────────────────────────────────┐
│  ▁█▄                                                                │
│ ▃███▆▃▃                                                             │
└─────────────────────────────────────────────────────────────────────┘
┌  runs  ─────────────────────────────────────────────────────────────┐
│ 019402f1-000  screening    running    ███████████    140 steps      │
│ 019402f0-000  onboarding   completed  412ms                         │
│ 019402ef-000  screening    failed     1200ms                        │
└─────────────────────────────────────────────────────────────────────┘
  everything landed — 2 completed, 1 failed
```

Three things earn their place. **A gauge per running run**, against your own
step limit rather than a guess — a run at step four of a possible five hundred
has barely started, and a spinner would imply otherwise. **A sparkline that
builds as you watch**: a deploy that spikes and drains looks different from one
that spikes and stays, and that shape is the reason to leave this open. And a
**verdict** when everything lands, with the failures counted — "everything
landed" without the number would be the wrong answer.

It **stops on its own** once nothing is running, because a command that has
answered the question should give the prompt back. `q` leaves early.

## diff

```bash
trazium diff screening.yaml screening-new.yaml     # two files
trazium diff 6d269374b8e8… 9f3ac21b77de…           # two stored versions
trazium diff 6d269374b8e8… screening.yaml          # one of each
```

```
+ node  approve  (approval)
~ node  score  model.llm -> model.agent
~ score.prompt  summarise -> summarise, then score against the rubric
~ node  score  moved
+ edge  score -> approve
- edge  score -> done
```

A node's position is part of the definition — a diagram that drifts from the
one an auditor was shown is not evidence of anything — so dragging a node
across the canvas really is a new version, and `moved` says so. It comes last
and without coordinates: autolayout moves everything at once, and a rewritten
prompt buried under eleven lines of numbers is a change nobody read.

**About meaning, not about typing.** What is compared is the canonical form, so
two files that differ only in whitespace, key order or quoting are the same
version and say so:

```bash
trazium diff a.yaml b.yaml
# identical — same canonical form, same version
```

Two files need no account, exactly like `validate`. A stored version is the
only reason this reaches for a token.

The editor makes the same comparison, from the same rules: the **Versions**
pane has a *Compare* button on every version, which shows what changed between
it and the canvas. Same two hashes, same answer — a reviewer reading the pull
request and the author looking at the screen being told different stories is
how a deploy goes out that nobody meant.

## pause · resume · kill

```bash
trazium pause  019402f1-… --reason "spending more than it should"
trazium resume 019402f1-…
trazium kill   019402f1-… --reason "wrong environment"
```

**Nothing is killed.** All three ask, and the engine stops at its next
checkpoint: between steps, and inside an agent also between loop iterations —
one step can be twenty model calls and several minutes, and somebody who
pressed stop should not wait for the whole loop. A run torn down mid-step is a
run whose log says it was doing something it never finished, which is worse
than one that took a second longer to stop.

**`--reason` is required for the two that stop work**, and not for politeness.
"Somebody stopped this run in March" is not an answer anybody can act on a year
later, and the person pressing the button is the one who knows why. The reason
and the actor go into the chain with the event, which is what makes an
intervention evidence rather than an anecdote. Resuming needs no reason:
letting work continue requires no defence.

**A pause is not a failure and not an approval.** An approval is the workflow
asking; a pause is a person interrupting. `resume` continues from exactly where
it stopped — completed steps are in the log and are not repeated, and an agent
that was paused mid-loop restores its conversation rather than starting a new
one and calling every tool a second time.

## test · cassettes

```bash
trazium cassettes --workflow screening
trazium test screening --cassette 0193f2c1-…          # replay a recording, exit 1 on drift
trazium test screening --fault score=timeout          # inject a fault, exercise the error path
trazium test screening --fault score=malformed        # a node that succeeds with garbage
trazium test --suite tests.yaml                       # a whole suite, for CI
```

A **cassette** is a recorded run, replayed without touching the world. In
cassette mode the engine never calls a model or an endpoint — it looks up what
the recording produced for each node and returns it. That is what makes a
workflow testable in CI: the same graph, the same data, no money spent and no
external service that has to be up.

Record one from any completed run — **Save as cassette** in the UI, or the API.
Then `trazium test` replays the workflow's *current* definition against it:

```
screening  ✓ matches the cassette  (0193f2c1-…)
screening  ✗ cassette drift at `score`: its request changed since the recording (0193f2c2-…)
```

The match is by node and by **request** — the node's configuration together
with its input. So an edited prompt is a changed request, and the run says so
instead of serving the old answer. `--policy fail` (the default) stops and names
the drift; `--policy live` executes what drifted, which is the one mode that can
make a real call.

### Fault injection

`--fault node=kind` makes a node misbehave instead of executing, so the
workflow's own error path is what gets tested — no external call is made. Three
kinds, three behaviours:

| Kind | What the node does | What it tests |
|---|---|---|
| `timeout` | fails, as if the call never returned | the run fails at the node |
| `500` | fails, as if the service answered 500 | the run fails at the node |
| `malformed` | **succeeds** with garbage output | whether a downstream node guards its input — the failure surfaces there, not at the fault |

The first two stop the run where the fault is; `malformed` is the interesting
one, because the node "worked" and the trouble shows up downstream, at whatever
was supposed to check the shape.

`test` exits **1** whenever the run does not complete — a drift, an injected
failure, a downstream guard that caught a malformed output — so it drops
straight into a CI gate.

### Suites

`--suite <file>` runs a whole file of cases. A suite is committed next to the
workflows it tests, and each case says what it expects:

```yaml
suite: screening
cases:
  - name: baseline still matches
    workflow: screening
    cassette: baseline            # a cassette id, or a name resolved to the newest
    expect: { state: completed }

  - name: a malformed answer is caught by the guard
    workflow: screening
    faults: { score: malformed }
    expect: { state: failed, at: check }   # not at `score` — the guard downstream
```

`expect.state` is `completed` or `failed`; `expect.at`, for a failed case, is
the node the failure surfaced at — which is the assertion that turns "it broke"
into "the malformed output reached the guard". A cassette is named rather than
pinned by id, so re-recording it does not break the suite.

`trazium test --suite tests.yaml` runs every case, prints a line each, and
exits non-zero if any did not hold. Under GitHub Actions it also annotates the
failing case, so a reviewer sees which one broke in the pull request's files
view without opening the run — which is the whole point of running it in CI.

The [GitOps example](../examples/gitops/) wires this into the Action as a
`test` job between validate and deploy.

## export

```bash
trazium export 019402f1-…                          # one JSON object per line
trazium export 019402f1-… | jq 'select(.type=="step.failed")'
trazium export 019402f1-… --bundle evidence.tar    # the archive
```

**An audit trail nobody can take away with them is a dashboard, not evidence.**
So a run leaves as files.

The default is the chain, one JSON object per line, on stdout. That is what
`jq` reads from a pipe and what Splunk, Loki and every log pipeline written in
the last decade ingests without being asked twice. No pretty printing, because
a newline inside a record is what turns a log file into something a pipeline
silently truncates.

`--bundle` writes a tar instead:

```
VERIFY.md                 the cover page: the seal, and how to check it
events.jsonl              the same lines
payloads/<hash>.json      the payloads those events point at
manifest.json             what the bytes are, and how to check them
SHA256SUMS                the same digests, for `shasum -a 256 -c`
```

`VERIFY.md` is the chain-of-custody cover. It carries the **seal** — the run's
chain head, the single hash that fingerprints the whole history — and walks a
compliance officer through verifying the bundle with no account and no help
from you: `shasum -a 256 -c SHA256SUMS` for the files, and the independent
[`trazium-verify`](https://github.com/Trazium/verify) for the chain. It states
plainly what verification proves (integrity) and what it does not (provenance).
It is deterministic, so two exports of one run carry the same cover byte for
byte, and it is sealed like every other file — a tampered cover is caught too.

**Two checksums, answering different questions.** The chain is blake3 over
canonical JSON and proves the *log* was not edited — `trazium verify` checks
that. The manifest is sha256 over the bytes in the archive and proves the
*files* are the ones we handed over. The second is deliberately something an
auditor can check with no tooling of ours installed; a checksum that requires
our software to verify adds nothing to a conversation about whether to trust
our software.

The archive has **no timestamp of its own**. Two exports of the same run are
the same file, because somebody comparing them is asking whether the evidence
changed, not whether the clock moved.

**Checking it needs nothing of ours.** [`trazium/verify`](https://github.com/Trazium/verify)
is an open-source Rust tool that reads a bundle and checks the chain, the
payloads and the file digests — reimplementing the canonical-JSON rules from
the spec rather than sharing our code, so a bug in ours cannot hide in it.
`trazium-verify evidence.tar` exits 0 or 1. `trazium verify` (below) checks the
same chain against the live database; the standalone tool checks a bundle
against itself, offline, by somebody who does not trust us.

## stop · release · stopped

```bash
trazium stop --workflow refunds --reason "wrong rubric in prod"
trazium stop --env prod        --reason "incident 4412"
trazium stop --org             --reason "incident 4412, containment"

trazium stopped
trazium release <switch>                                  # step one
trazium release <switch> --token <token> --reason "..."   # step two
```

`kill` stops one run. **`stop` stops everything in a scope, and keeps it
stopped.** Three things happen in order, and the order is the point: new runs
are refused first, then the queue is drained, then everything still going is
asked to stop through the same cooperative signal `pause` uses. A switch that
stopped what was running while the queue kept starting more would have stopped
nothing.

It tells you what it caught, because the count is the thing worth knowing:

```
stopped env prod — 14 run(s) told to stop
nothing new starts until this is released:
  trazium release 0193f2c1-...
```

**Releasing is two steps.** The first prints what is about to be released and
who engaged it; the second echoes a token back. A switch a distracted click can
release is a switch nobody trusts enough to engage, and the pause between the
two is the feature rather than an obstacle. The second command is printed
rather than asked for interactively, so this works the same over SSH, in a
runbook and in a pipeline.

**Nothing that was stopped is restarted.** Releasing means new runs may start
again. The engine is not going to guess which of a hundred cancelled runs
somebody still wanted, and silently resuming them is the second incident.

Both `stop` and `release` need `admin`. `write` runs workflows; this ends them,
and a deploy key should not be able to stop a company.

## policy

```bash
trazium push policy.yaml                              # a policy is a definition
trazium policy screening --env prod --policy policy.yaml
```

A **policy** is the rules a workflow runs under — a token budget, an allowed-
tools list, nodes that always need approval, patterns that must not appear in
what flows through a step. It is a document of its own, pushed like any
definition (its `kind: policy` tells the platform what it is), and **bound to a
workflow by its own ref**.

```yaml
version: 1
kind: policy
name: refund-guardrails
budget: { max_tokens: 50000, max_iterations: 20 }
allowed_tools: [lookup, refund]
require_approval_on: [refund]
deny_patterns: ["(?i)ignore (all|previous) instructions"]
on_violation: block          # block, approval or warn
```

`trazium policy <workflow> --env prod --policy policy.yaml` points the workflow
at it. The **workflow's own version is untouched** — tightening a budget is a
change to the binding, not a new deploy, and the next run picks it up. Every run
records the policy hash it ran under, so which rules governed a run is
answerable from the run.

The budget is the one that cuts a runaway agent: the loop checks it before each
turn and stops, with a `policy.violation` event, before the bill it would
otherwise run up. Patterns compile at push, so a deny rule that could never
match is refused where somebody can still fix it.

## completions

```bash
trazium completions zsh  > ~/.zfunc/_trazium
trazium completions bash > /etc/bash_completion.d/trazium
trazium completions fish > ~/.config/fish/completions/trazium.fish
```

Generated from the same command tree the binary parses, so a subcommand added
tomorrow completes tomorrow.

## logs

```bash
trazium logs 019402f1-…
```

```
ok    inbound                    12ms
          1  run.started         user:ada
          2  step.started        runtime
          3  step.completed      runtime
ok    score                    3000ms  3815 tok
          4  step.started        runtime
          5  llm.called          provider:anthropic
          6  step.completed      runtime
FAIL  notify                   1000ms
          7  step.started        runtime
          8  step.failed         550 unknown recipient
```

The run as steps rather than as a wall of events, with the failure's own
sentence on its line — which is usually why you ran the command. The number
beside each line is the `seq`, and it is what `replay --from` takes.

## replay

```bash
trazium replay 019402f1-… --from 7
# 019402f2-…  — replaying 019402f1 from seq 7
```

A new run. The steps the parent completed before that position are carried
over — not re-executed — and each says which parent event it came from. The
failure stays in the original log exactly as it happened.

## dash

```bash
trazium dash
```

A live view: what is running, what is queued, which versions are promoted
where, who moved them, and whether the control-plane chain still verifies.
Quit with `q`.

## verify

```bash
trazium verify 019402f1-…
```

```
run 019402f1-…  chain head 7d4a1f6b2c9d
  ok    chain.walk       142 events, every hash follows its predecessor
  ok    payload.hashes   every payload matches the hash inside its event
  ok    definition       the version this run executed still resolves
exit 0
```

Diverged, it names the position:

```
  FAIL  chain.walk       seq 47: stored hash does not follow seq 46
exit 1
```

**In CI**, that exit code is the whole integration:

```yaml
- name: the record still adds up
  run: trazium verify ${{ steps.run.outputs.run_id }}
```

---

## Configuration

| | |
|---|---|
| `TRAZIUM_TOKEN` | Used by `login`, and by any command when no token is stored. |
| `TRAZIUM_HOME` | Where the token lives. Defaults to `~/.trazium`. |
| Config file | `~/.trazium/config.json` |

The environment outranks the file, so a pipeline does not need a login step.

## In GitHub Actions

```yaml
- uses: Trazium/trazium-app/actions/setup@v1
  with:
    token: ${{ secrets.TRAZIUM_TOKEN }}
- run: trazium validate workflows/*.yaml
```

That is the whole install: the release for this runner, checked against the
checksum published beside it, on `PATH`. Give it a `version:` to pin a tag, and
leave `token:` off any job that runs on pull requests — `validate` needs no
account, and a pull-request job runs code from forks.

The full recipe, with push and promote on merge, is the
[GitOps example](../examples/gitops/README.md).

## See also

- **[Quickstart](quickstart.md)** — first run in ten minutes.
- **[GitOps recipe](../examples/gitops/README.md)** — push, promote and verify
  from a pipeline, using the official `actions/setup` action.
- **[API](api.md)** — the same surface over HTTP.
