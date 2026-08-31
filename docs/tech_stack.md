# Tech stack

What we use and why. The bias throughout: few moving parts, boring where boring works, and no dependency that a solo founder cannot operate at 3am.

## Repository layout

```
crates/
  core/      canonical JSON + hashing, event log, verify, refs, definitions
  runtime/   executor, queue, node implementations, agent loop
  api/       axum HTTP surface (/v1)
  cli/       the `trazium` binary
app/         TanStack Start application (SSR + UI)
packages/    versioned workflow bundles (definitions, not code)
docs/
```

A cargo workspace plus one pnpm app. CI runs `cargo build/test/clippy/fmt` and `pnpm build/typecheck` on every push; green in under 10 minutes is the bar. A multi-stage Dockerfile produces the single runnable image.

## Backend — Rust

| Choice | Why |
|---|---|
| **Rust** | The chain, the canonicaliser and the verifier are correctness-critical and long-lived. Also what makes a single self-hosted binary plausible. |
| **axum** | Thin, tower middleware ecosystem, same async runtime as the executor. Auth, rate limiting and `SET LOCAL app.tenant_id` are all middleware. |
| **tokio** | One runtime for HTTP, workers and node execution. Per-tenant semaphores are a primitive, not a subsystem. |
| **sqlx** | Compile-time-checked queries against a vanilla Postgres schema, and migrations that must be idempotent from zero. No ORM: RLS and partitioning are easier to reason about in SQL. |
| **clap** | CLI argument parsing. Config in `~/.trazium/`, distribution via GitHub Releases (linux/mac binaries), homebrew tap later. |
| **BLAKE3** | Fast, modern hash for the chain. **SHA-256** computed alongside for export manifests because auditor tooling expects it. |
| **argon2** | API token hashing. |
| **AES-256-GCM** | Envelope encryption for BYOK credentials and workspace secrets: master key from env/file → per-tenant data key → per-secret ciphertext. |
| **rquickjs** | Embedded JS for code nodes with hard CPU, memory and wall-clock limits and no network or filesystem. The interpreter's interrupt handler is what gives a clean CPU bound rather than a hung worker. |
| **wasmtime + CPython/WASI** | The Python runtime for code nodes. Fuel metering and epoch interruption give the same hard CPU bound the JS interpreter gets, and the WASI sandbox denies network and filesystem by construction rather than by policy. |

### Two languages, one sandbox contract

Customers write transforms in the language their team already uses, so code
nodes support **both JavaScript and Python**. That is two interpreters, which is
a real cost, so it is paid once and behind one boundary:

```rust
trait Sandbox {
    fn eval(&self, source: &str, input: Value, limits: Limits) -> Result<Value, SandboxError>;
}
```

Both implementations satisfy the same contract — identical limit semantics
(CPU, memory, wall clock), identical `SandboxError` variants, identical denylist
redaction of resolved secrets, and identical events emitted. A code node's
`language` key selects the implementation and changes nothing else, which is
what keeps the event log uniform across the two.

Neither runtime gets network or filesystem access. Anything a transform needs
from outside comes in as its input and leaves as its output, so every external
call remains a node with its own recorded request and response.

### The lifecycle of a code node

Author, analyse, instantiate, run. The order matters, and no stage is skipped.

1. **Authored against placeholders.** The source references credentials by name
   (`{{secrets.salesforce_token}}`), never by value. The name is part of the
   definition and travels with it; the value is per environment and stays in the
   vault, which is what lets one hash run everywhere.
2. **Saved, then statically analysed.** `POST /v1/definitions` parses every code
   node before the definition is accepted — it never executes it. Refusals:
   dynamic evaluation (`eval`, `new Function`, `exec`, `compile`), filesystem or
   process access, network calls outside the injected `http` client, and secret
   literals matching a known credential shape. The findings are stored with the
   definition, so what the analyser said about the code that ran is answerable
   later without re-running anything. A refused push writes nothing.
3. **A sandbox is instantiated per step.** Created when the run reaches the
   node, destroyed when the step ends, never reused across steps or runs.
   Injected: `input`, the resolved subset of `secrets` this node names, the
   audited `http` client, and `log`. Nothing else — no `process`, no `os`, no
   `fs`, no ambient network stack.
4. **Executed on demand or on schedule.** Manual run, webhook and scheduler take
   the identical path and write the identical events, each with its own payload
   hash chained to the previous — so `trazium verify` needs no special case for
   code nodes.

The analyser is a gate, not a proof. It catches the classes above and does not
establish correctness, which is precisely why the sandbox sits underneath it:
two independent mechanisms, because either alone is a single point of failure.

Python is the heavier of the two — a CPython build on WASI is measured in
megabytes and takes longer to instantiate than a QuickJS context. It is
instantiated lazily and pooled per worker; a workflow with no Python node never
pays for it.

## Data

**Postgres (Neon).** Vanilla — no extensions we could not run ourselves, except `pg_partman` for monthly partitioning of `events`, which also gives retention as a cheap partition drop instead of a delete storm.

It carries three jobs deliberately:

- *Tenancy*: RLS on every data table. Isolation is enforced below the application, so an application bug is not a data breach.
- *Queue*: `FOR UPDATE SKIP LOCKED`. No Redis. One stateful dependency to back up, restore and reason about; revisit only when the queue is measurably the bottleneck.
- *Event store*: append-only by grant — the application role has no `UPDATE` or `DELETE` on `events`, which is tested, not assumed.

**Cloudflare R2** (S3-compatible) for payloads, behind a `PayloadStore` trait with a filesystem implementation. Same tests run against both, so self-hosted is not a second code path. Content addressing gives deduplication.

If event-log aggregation in Postgres starts to hurt, that is the signal to add a ClickHouse projection — not before.

## Frontend

| Choice | Why |
|---|---|
| **TanStack Start** | SSR React with typed routing and server functions; one deployable app rather than a separate SPA plus BFF. |
| **WorkOS AuthKit** | Email+password and Google, organisation-centric with invitations, and OIDC single sign-on without building a second integration for it later. Session maps to `app.tenant_id`. Cheaper than running our own session layer; the trade against a self-hostable option is that self-hosted deployments need their own identity path. |
| **@xyflow/react** | The visual workflow editor (post-launch). Custom nodes styled by the design system; saving goes through the same definition endpoints as the CLI. |

The UI is not privileged: it holds no write path the API does not expose. Ink-and-copper theme, ledger-style tables — the visual language is meant to read as a record, not a dashboard.

## Third-party services

| Service | Role |
|---|---|
| **Resend** | Transactional email: invitations, approval requests, quota warnings. |
| **Lemon Squeezy** | Online payment: hosted checkout, customer portal, and webhooks into `entitlements` → `tenant_limits`. Chosen because it is a **merchant of record** — it sells, we do not, so EU VAT, OSS filing, intra-community reverse charge and correct invoices are its problem rather than ours. For a Spanish company selling to businesses in a dozen countries that is not convenience, it is the whole compliance job we do not have to build or audit. Enterprise does not go through it at all: a signed contract and a SEPA transfer, with the plan set by hand. |
| **Anthropic / OpenAI / Azure OpenAI** | Model providers, always with the customer's own keys (BYOK) behind an `LlmProvider` trait. We never resell inference. |
| **Slack, Google Sheets** | Action node targets. Sheets uses the customer's service account. |
| **Cloudflare Turnstile** | Signup abuse protection. |
| **Sentry + tracing** | Errors and spans tagged with tenant and run so a production report is one click from its timeline. |

## CI/CD and operations

- **GitHub Actions** for internal CI, and as the customer-facing integration path: a documented recipe using the CLI to push and promote on merge to main, with an official packaged Action later.
- **Backups**: nightly `pg_dump` to R2 with 30-day retention, and a restore that is timed and documented, not assumed. Under an hour is the target.
- **Security before launch**: rate limits, security headers, Turnstile, `cargo audit` + `pnpm audit` in CI, and an OWASP checklist archived with a date — that archive is also our own CRA evidence.

## Rejected or deferred

| Not used | Reason |
|---|---|
| Redis | The Postgres queue is sufficient at expected volumes and removes a stateful service. |
| Kubernetes | One image, one Postgres, one bucket. Compose on a VM until scale argues otherwise. |
| An ORM | RLS, partitioning and the append-only grant are clearer as SQL. |
| Temporal / durable-execution frameworks | The event log already *is* the durability story; an external orchestrator would duplicate it and own state we need to hash. |
| A vector database | Nothing in the launch scope retrieves by embedding. Add when a feature needs it. |
| A single interpreter for both languages | Considered and rejected. Running JS on the Python runtime or the reverse means a transpilation layer in the trust boundary, and the whole point of the sandbox is that it is small enough to reason about. Two interpreters behind one `Sandbox` trait is the cheaper honesty. |
| SAML | OIDC covers Entra/Google/Okta. SAML via WorkOS only if a signed deal requires it. |
