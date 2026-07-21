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
| **rquickjs** | Embedded JS for transform nodes with hard CPU, memory and wall-clock limits and no network or filesystem. Chosen over a WASM runtime because customer-authored transforms are written in JS, and the interpreter's interrupt handler gives a clean CPU bound. |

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
| **better-auth** | Email+password and Google, organisation-centric with invitations. Session maps to `app.tenant_id`. Cheaper than running our own session layer, and self-hostable. |
| **@xyflow/react** | The visual workflow editor (post-launch). Custom nodes styled by the design system; saving goes through the same definition endpoints as the CLI. |

The UI is not privileged: it holds no write path the API does not expose. Ink-and-copper theme, ledger-style tables — the visual language is meant to read as a record, not a dashboard.

## Third-party services

| Service | Role |
|---|---|
| **Resend** | Transactional email: invitations, approval requests, quota warnings. |
| **Stripe** | Checkout, Portal and webhooks into `entitlements` → `tenant_limits`. At launch, early-access billing is Payment Links handled by hand; automation comes later. |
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
| WASM sandbox | rquickjs matches the language customers write transforms in; revisit if untrusted non-JS code becomes a requirement. |
| SAML | OIDC covers Entra/Google/Okta. SAML via WorkOS only if a signed deal requires it. |
