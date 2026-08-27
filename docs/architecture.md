# Architecture

Derived from [backlog.md](backlog.md). This describes the target shape of the system through launch (M0–M7), with the fast-follow and phase-2 pieces marked.

## Design invariants

These are the decisions that are not retrofittable (`CORE` in the backlog). Everything else is replaceable.

1. **The log is the source of truth.** Run state is a fold over events, not a mutable row. Recovery, replay and evidence all fall out of this one choice.
2. **Content addressing everywhere.** Definitions, policies, harnesses and payloads are identified by hash of their canonical form. Two YAML files that differ only in formatting produce the same hash.
3. **Tenant isolation at the database, not the application.** RLS on every data table; an application bug cannot leak across orgs.
4. **Secrets never materialise outside the executing node.** Resolved in memory immediately before the node runs; the log records the reference `{{secrets.x}}`, never the value.
5. **One write path.** The UI calls the same `/v1` endpoints as the CLI. No privileged internal route.

The CLI (`crates/cli`, binary `trazium`) is the launch interface: `login`, `validate`, `push`, `promote`, `verify`. `validate` runs the server's own parser and rules against files on disk with no network and no token — the pre-push hook — and `verify` exits with the report's own code, so a pipeline gates on the chain without parsing anything. Config lives in `~/.trazium/config.json` (mode 600); `TRAZIUM_TOKEN` and `TRAZIUM_API` override it, so CI never writes a credential to disk.

## Component map

```
                    ┌──────────────┐
   browser ───────► │  app/        │  TanStack Start (SSR + UI)
                    │  AuthKit     │
                    └──────┬───────┘
                           │  HTTP /v1 (Bearer token, scoped)
   trazium CLI ────────────┤
   webhooks / CI ──────────┤
                    ┌──────▼───────┐
                    │ crates/api   │  axum: routing, authn/z, rate limit,
                    │              │  SET LOCAL app.tenant_id per request
                    └──────┬───────┘
              ┌────────────┼────────────┐
     ┌────────▼───────┐    │    ┌───────▼────────┐
     │ crates/runtime │    │    │ crates/core    │
     │ executor,      │    │    │ canon+hashing, │
     │ queue, nodes,  │    │    │ event log,     │
     │ agent loop     │    │    │ verify, refs   │
     └────────┬───────┘    │    └───────┬────────┘
              │            │            │
        ┌─────▼────────────▼────────────▼─────┐
        │ Postgres (Neon)   │  Payload store  │
        │ events, defs,     │  R2 / S3 / fs   │
        │ refs, queue, RLS  │  content-addr.  │
        └───────────────────┴─────────────────┘
```

`packages/` holds versioned workflow bundles (e.g. Recruiting) as plain definitions — they install through the same push/promote path a customer uses.

## Data model (core tables)

| Table | Purpose | Notes |
|---|---|---|
| `orgs`, `users`, `org_members`, `api_tokens` | Tenancy and auth | Token hashes argon2; scopes `read`/`write`/`deploy`/`admin`/`ingest` (the last reserved for F-116). Revocation writes `revoked_at`, never a delete. Lookup is by prefix through `app_token_by_prefix`, a SECURITY DEFINER function — the one deliberate hole in RLS, because a request presents a token before its tenant is known |
| `events` | The chain | Partitioned monthly (pg_partman). `(tenant_id, run_id, seq, event_type, payload_hash, event_hash, prev_hash, created_at)`. App role: INSERT/SELECT only |
| `chain_heads` | Latest hash per run | Written in the same transaction as the event — this is what makes appends atomic |
| `definitions` | Immutable workflow/policy versions | `(tenant_id, def_hash, kind, content jsonb, created_by, created_at)`; insert is idempotent by hash. YAML (or JSON — JSON is YAML) parses into the structs in `crates/core/src/def.rs`, and the canonical JSON of *that* shape is what hashes, so the editor and `curl` produce one version. Those structs are also the schema: `schemars` derives `packages/workflow-v1.schema.json`, served from `GET /v1/schema/workflow-v1.json` and pinned by a test, so a customer's YAML language server validates against exactly what the server enforces |
| `refs` | Environment pointers | `(tenant_id, workflow_slug, env_slug, def_hash, previous_hash, updated_by)`. `PUT /v1/workflows/{slug}/refs/{env}` scoped `deploy`, so a token that pushes definitions cannot decide which is live. Every change emits `ref.updated {workflow, env, from, to}` onto the organisation's control-plane chain — a run id derived from the org, verifiable by the same `verify` as any execution, so the promotion history is evidence and not a table. Rollback is the same call pointed backwards |
| `secrets` / `tenant_keys` | BYOK provider keys and workspace secrets | Envelope encrypted: master key (env or file, KMS in production) → per-tenant data key → AES-256-GCM per value. Write-only over HTTP: a list shows the provider and the last four characters, and no endpoint returns a value. Resolution lives in the runtime, at the step that needs it — a key rotated mid-run does not disturb a run that already resolved. A key is checked against its provider before it is stored |
| `secrets` | Generic workspace secrets | Same envelope scheme. Write-only API: reads return metadata, never the value |
| `tenant_limits` | Concurrency, retention, per-run caps | Fed by entitlements from billing |

**Two auth planes, and they do not meet.** A person signs in with WorkOS; the api verifies the AuthKit access token against WorkOS's published keys, provisions the organisation, user and membership on first sight, and acts with the role the membership holds. A machine presents an API key and acts with the scopes that key was minted with. The `trz_` prefix decides which plane a credential belongs to and there is no fallback between them — a request's identity must never depend on which attempt happened to succeed. Key management (`/v1/tokens`) is session-only: no API key can mint or revoke an API key, whatever scopes it holds, because a leaked CI token that could mint an admin key is not a leaked token but a compromised organisation. Both planes land on the same `app.tenant_id`, so RLS is unchanged.

**Three ways a run starts**, and the log tells them apart: `runs.trigger` and the `run.started` event both name the origin. A **webhook** is one opaque token per workflow *and* environment — staging must not be able to trigger production — with optional HMAC-SHA256 over the body; the URL is the credential, and everything wrong answers 404 so a probe cannot learn which URLs are real. A **schedule** lives in the definition, versioned with the workflow; a reconciler makes the `schedules` table agree with what each environment points at, and firing is a claim that moves `next_run_at` before handing the row over, so several processes ticking fire it once between them. **By hand** is `POST /v1/runs`.

**Secrets in a run.** A definition names a secret (`{{secrets.slack_token}}`) and never holds one. The engine materialises a node's config immediately before the step runs — the one place a value is decrypted — and drops it when the step ends. What is written is masked twice over: the definition in the log still says `{{secrets.x}}`, and anything a resolved value reaches anyway is replaced before the payload is hashed, because the log is append-only and a leak into it cannot be taken back. Promotion is refused when the target environment lacks a name the definition mentions, so a missing secret fails while somebody is looking at the screen that promoted it rather than three hours into a run.

**Human-in-the-loop.** An `approval` node parks a run in `waiting_approval` and the worker releases its claim — a workflow waiting three days for a manager costs a customer nothing and blocks nobody. The question and summary are rendered from the step's input and recorded with a hash of the context the person was shown, so "what were they looking at?" is answerable. Deciding re-queues the run, and it leaves by the edge labelled `granted` or `denied`. Three doors: a signed-in person, an API key with `write`, or a link in an email carrying a token signed for exactly one approval — forwarding that email hands over one decision, not an account, and the token stops working once the decision is made. A timeout is a decision the definition made in advance, swept by the same tick that fires schedules.

**Per-run limits** come from the same `tenant_limits` row: 30 minutes of wall clock, 10 MB per step payload, 500 steps, per tier. Time and step count are checked between steps, like cancellation, so a run is stopped at a boundary rather than halfway through something; a payload is sized before it is written, because an oversized one that reached the log would already have cost the storage the limit exists to bound. Breaking one is `run.failed {error: "limit_exceeded", limit, detail, docs}` — which limit, what the run did, what it was allowed, and where to read about changing it. Steps spent by a previous life of a resumed run count against the ceiling, or a limit could be reset by restarting a process.

**The queue** is Postgres, not Redis: one datastore to operate and a claim that lives in the same transaction as the record of making it. Workers claim with `FOR UPDATE SKIP LOCKED`; per-tenant concurrency comes from `tenant_limits.concurrency`, enforced under a per-organisation advisory lock so "three slots" means three rather than three-ish. A tenant at its limit is skipped rather than blocking the queue — one busy customer must never stall another's work. A claim is a row, so a worker that dies leaves one the reaper releases; the run itself is safe either way, because the engine resumes it from the log. `GET /v1/usage/slots` reports the same numbers the limiter enforces.

**The engine** (`crates/runtime`) walks a definition one node at a time, writing `step.started` / `step.completed` / `step.failed` as it goes. Run state is a fold over that log; `runs.state` is a projection kept for listing. Recovery follows from it: at boot the engine finds runs left `pending` or `running`, reads which steps already completed, and continues from the first that did not — nothing is replayed, so nothing happens twice. Cancellation is cooperative and durable — `POST /v1/runs/{id}/cancel` writes `run.cancel_requested` and the engine stops at its next step boundary, which is the shape F-152's pause/resume needs. A run pins the `def_hash` it executes when it starts, so a ref that moves afterwards cannot change what a run says it ran.

All data tables carry `tenant_id` with RLS `tenant_id = current_setting('app.tenant_id')`. The API middleware issues `SET LOCAL` per request; the CLI and webhooks go through the same middleware. Partitions carry their own row security and are not reachable by the app role at all — policies are not inherited by partitions, so RLS on a partitioned parent says nothing about `SELECT * FROM events_2026_08` (0014). The four functions that run before a tenant is known — token lookup, session resolution, work claiming, recovery — are SECURITY DEFINER and each returns one narrow answer; everything else, including every read the engine makes, goes through a tenant transaction. A query that forgets reads nothing, which is the failure mode to design for: it looks like an empty result, not like an error.

## The chain

Every event is hashed over its canonical JSON plus its predecessor:

```
event_hash = blake3( canon(event) || prev_hash )
```

Canonicalisation (`crates/core`, the `trazium-canon` module) sorts keys, normalises numbers and applies NFC, so the hash is stable across producers — Rust and the JS fixtures must agree, and golden vectors in the repo enforce it. SHA-256 is computed alongside BLAKE3 for export manifests, because auditors' tooling expects it.

`verify(run_id)` walks the chain, recomputes each hash, and returns either `ok` or the first divergence with its `seq`. Two checks, because two independent things can be tampered with: `chain.walk` recomputes every `event_hash` from the stored fields and its predecessor (an edited row, a deleted event, a rewritten `chain_heads`), and `payload.rehash` rehashes the bytes each event points at (a blob rewritten in object storage, which leaves the chain itself intact). `POST /v1/runs/{id}/verify`, scoped `read` — a verifier that needed `write` would push customers to hand their CI a token that can change things. Every invocation writes a `verifications` row, which the app role can neither update nor delete.

Payloads over 32 KiB live in the payload store, not the row: `PayloadStore::{put(bytes) -> Hash, get(Hash) -> bytes, signed_url}`, an S3-compatible backend (R2 in cloud, MinIO in dev) and a filesystem one for self-hosted and air-gapped. Content addressing gives deduplication for free, keeps the same code path in both deployments, and makes the read path self-checking: `get` rehashes what it read and refuses to return something that is not what was asked for. `GET /v1/payloads/{hash}` hides the difference — a redirect to a signed URL where the backend can sign one, the bytes streamed by the api where it cannot.

## Execution

**Queue.** Postgres, no Redis: `SELECT ... FOR UPDATE SKIP LOCKED` for claiming work, tokio workers, and a per-tenant semaphore bounded by `tenant_limits.concurrency`. Two tenants cannot steal each other's slots. Dropping Redis is a deliberate operational simplification — one stateful dependency, one backup story.

**Run FSM.** `pending → running → waiting_approval → completed | failed | cancelled`, derived from the log rather than stored. On startup the runtime finds orphaned runs and resumes from the last completed step; per-node-type idempotency is documented, because "resume" is only safe where re-execution is.

**Cancellation and pause** are cooperative: a control signal checked between steps (and between agent-loop iterations), producing a clean stop at the next checkpoint rather than a kill. Every transition carries the human actor and a reason.

**Node types.**

- *Triggers* — webhook (unique URL per workflow+environment, optional HMAC), cron (versioned inside the definition, as it should be), manual.
- *Logic* — branch and loop, plus JS transforms in an embedded rquickjs sandbox: ~2s CPU interrupt, 128MB, 30s wall clock, no network, no filesystem. `while(true){}` fails that run cleanly and touches nothing else.
- *Actions* — HTTP (configurable retries/timeout), Slack, email via Resend, Google Sheets. Every external call is an event with request and response refs.
- *LLM call* — two wire formats cover the field: Anthropic's, and the OpenAI-compatible one that OpenAI, Azure, Groq, vLLM and Ollama all speak. A provider is a base URL, an auth header and one of those two shapes, so a customer pointing `base_url` at their own gateway works without the engine learning anything. The `llm.called` event records the model string the provider actually returned — never the alias that was asked for — plus prompt and response hashes, tokens and latency; the prompt and response themselves are the step's payload, inside the chain. A `schema` in the node is checked against the response, so a structured promise that is not kept fails the step rather than travelling on as a string.
- *Agent* — a tool-use loop over the LLM node. The tools are the nodes the agent points at, so what an agent may reach for is drawn on the canvas and reviewed in the same diff as everything else; there is no registry of capabilities to keep in step, and no way to widen the set at runtime. A tool call is an ordinary step, run by the same code with the same limits — the model only chooses the order. Bounded twice, by `max_iterations` and by a token budget: a loop that only counts can spend a fortune in ten turns on a long context, and one that only budgets can spin cheaply forever. Each turn emits `agent.decision {iteration, tool, args_hash, rationale, tokens_spent}` *before* the tool runs, so a run that dies mid-thought still says what it had decided to do.
- *Approval* — parks the run in `waiting_approval` without holding a concurrency slot; resumes from an emailed link or from the API.

**Per-run limits** (30 min total, 10MB per step payload, 500 steps, all tiered) exist so no single run can degrade the platform. A breach ends the run with an explanatory `run.failed {limit_exceeded}` event rather than a generic crash.

## Governance layer

- **Secrets resolution** happens when the node config is materialised, immediately before execution. Decrypted values are registered in the logger's denylist for the lifetime of the run, so redaction works by value as well as by pattern. Promotion is blocked if a definition references a secret that does not exist.
- **Policies** (phase 2) are themselves content-addressed definitions — budget, allowed tools, approval triggers, deny patterns — evaluated by an auditable Rust evaluator, bound by ref, and merged org → environment → workflow with "most restrictive wins".
- **Agent harness** (phase 2) is a block inside the agent node definition: tool allowlist with per-tool argument schemas validated *before* the tool runs, output guards, retry policy, stop conditions. A different harness is a different definition hash, so the run pins exactly which one governed it.
- **Kill-switch** (phase 2) is hierarchical — workflow, environment or whole org — draining the queue and blocking new launches until an explicit two-step re-arm with a mandatory reason.

## Evidence path

The run timeline in the app is a projection of the log, with payloads fetched lazily through signed URLs. The raw event table view stays available as a "Raw" tab for power users.

Export (phase 2) streams `events.jsonl` + `payloads/` + `manifest.json {chain_head, algos, sha256}` — the JSONL drops straight into `jq` or Splunk. The standalone verifier is a separate public Apache-2.0 repo, under 500 lines, with zero dependencies on the core: an auditor should be able to check an export without running or trusting Trazium.

## Deployment

Multi-stage Dockerfile producing one image; Postgres on Neon, blobs on R2. Self-hosted (phase 3) is the same artefact under docker compose with a TOML config, an offline ed25519-signed licence file, and an air-gap flag that disables all outbound calls. The payload store trait and the Redis-free queue are what make one codebase serve both.

## Deliberate non-goals for launch

- No visual editor at launch — YAML and CLI are the interface, with a read-only graph view as the fallback if the schedule slips.
- No self-serve billing at launch — 20 early-access customers are invoiced through Stripe Payment Links by hand.
- No import from n8n/Flowise/Make until demand justifies it; migration is done concierge, and the conversion story is best-effort with an honest gap report.
