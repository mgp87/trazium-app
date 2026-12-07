# Trazium

**GitOps for governed AI workflows.** Every execution is an immutable, hash-chained event log: which version ran, what went in, what the model decided, who approved it.

> Status: pre-launch. Public launch date: **4 November 2026**. Launch is CLI+YAML-first; the visual editor lands after.

## The problem

AI workflows in production are black boxes. When one fails — or when an auditor asks why the system rejected a candidate — there is no reproducible answer: not the exact version that ran, not the prompt, not the agent's decision, not who supervised it.

## The approach

- **Append-only, hash-chained event log.** `event_hash = blake3(canon(event) || prev_hash)`. The application role has no `UPDATE` or `DELETE` on the table. Alter one bit and `verify` reports the exact `seq`.
- **Content-addressed definitions.** A workflow or policy *is* its hash. "Production" is a pointer (`ref`) to a hash; deploying moves the pointer, and who/when is recorded as an event.
- **Replay.** From a run's timeline, relaunch from the exact step that failed, with the state it had.
- **Secure by default.** BYOK credentials and workspace secrets under envelope encryption — values never reach the database in clear, the event log, or internal logs.
- **Human oversight as evidence.** Per-step approval, live intervention, and a hierarchical kill-switch — the EU AI Act Art. 14 taxonomy, recorded as events.
- **Everything as code.** any governance artifact (workflows, policies, harness, boundaries, risk register, evals, alert rules) is a YAML definition: YAML -> canon -> hash with push/promote, changes as events. 

## Launch ICP

Technical agencies and platform teams in regulated sectors: people already running CLI+Git happily who need to hand evidence to compliance.

## Working loop

```bash
trazium login
trazium push                      # glob of YAMLs -> definitions (immutable hash)
trazium promote my-workflow --env prod
trazium runs --watch              # stays current, stops when nothing is running
trazium logs <run_id>             # the run step by step: duration, tokens, errors
trazium diff <a> <b>              # two versions, by meaning rather than by typing
trazium verify <run_id>           # CI-friendly exit codes
```

Everything the CLI does, the `/v1` API does; everything the UI does goes through those same endpoints. One write path.

## Documentation

**Start here**

- [Quickstart](docs/quickstart.md) — nothing to a verified run in ten minutes,
  from the terminal and from the application.
- [Concepts](docs/concepts.md) — the log as truth, content-addressed
  definitions, refs, replay. Twenty minutes and the rest stops being
  surprising.

**Reference**

- [Nodes](docs/nodes.md) — every node type, and which ones this build can run.
- [API](docs/api.md) — the `/v1` surface.
- [CLI](docs/cli.md) — the ten commands.
- [GitOps recipe](examples/gitops/README.md) — push, promote and verify from a
  pipeline.

The three references are checked against the code by
`crates/api/tests/docs.rs`: a route, a command or an executable node type that
is missing from its reference fails the build. Documentation rots quietly, and
the person who notices is a customer who concluded the feature did not exist.

**Internal**

- [Architecture](docs/architecture.md) — components, data model, flows.
- [Tech stack](docs/tech_stack.md) — what is used and why.
- [Security checklist](docs/security-checklist.md) — what is protected, and
  what is not yet, written as not yet.
- [Product backlog](docs/backlog.md) — features, milestones, DoD (Spanish,
  working doc).

## License

Apache-2.0 ([LICENSE](LICENSE)), the whole repository. The standalone verifier
(`trazium/verify`) was always going to ship under this licence — evidence must be
checkable without trusting us — and the rest of the build now ships the same way.
