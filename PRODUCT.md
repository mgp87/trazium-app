# Product


## Platform

web

## Users

Three first-class audiences, one product. It must read as developer-native and enterprise-credible at the same time — neither audience gets a degraded surface.

- **The author (primary, launch ICP).** Engineers at technical agencies and platform teams in regulated sectors. Already live on CLI + Git; comfortable with YAML. Their job: define workflows as code, push and promote them, and be able to answer "what exactly ran" without archaeology. They are under pressure from a compliance function they do not control.
- **The operator/manager.** Watches live runs, approves parked steps, intervenes, pulls the kill-switch. Often not the person who authored the YAML. Needs run state and human-decision points legible without reading a definition.
- **The auditor / compliance reader.** Non-engineer. Arrives with a question about one decision ("why was this candidate rejected") and must reach a defensible answer. Works from exports as much as from the app — `events.jsonl` + `payloads/` + `manifest.json`, checkable with the standalone Apache-2.0 verifier without trusting or running Trazium. Export legibility is a product requirement, not a convenience.

## Product Purpose

Trazium is GitOps for governed AI workflows. Every execution is an immutable, hash-chained event log: which version ran, what went in, what the model decided, who approved it.

AI workflows in production are black boxes. When one fails — or when an auditor asks why the system rejected a candidate — there is no reproducible answer: not the exact version that ran, not the prompt, not the agent's decision, not who supervised it. Trazium makes that answer exist by construction.

Success is that a run's evidence survives contact with someone who does not trust the vendor.

## Positioning

The mechanism a neighboring workflow tool cannot truthfully copy: **the log is the source of truth, and the artifact is its own identity.**

- Run state is a fold over an append-only, hash-chained event log — `event_hash = blake3(canon(event) || prev_hash)` — not a mutable row. The application role holds no `UPDATE` or `DELETE` on the table. Alter one bit and `verify` reports the exact `seq`.
- Definitions are content-addressed: a workflow or policy *is* its hash. "Production" is a pointer (`ref`) to a hash; deploying moves the pointer, and who moved it is itself an event.
- Human oversight is recorded as evidence, on the EU AI Act Art. 14 taxonomy: per-step approval, live intervention, hierarchical kill-switch.
- **Accountability is nominal, versioned, and ordered.** A named person — not a committee, not a mailbox, not a vacant role — is accountable for each definition in each environment, and the assignment is a chained event like everything else. Because the log preserves order, `verify` can prove the impact assessment was signed *before* production, which is the one thing a post-hoc governance artifact can never claim. Governance without a name attached is management wearing the word "governance"; the product's position is that the name is part of the record or the record is incomplete.
- Everything as code — workflows, policies, harness, boundaries, risk register, evals, alert rules are all YAML → canon → hash, pushed and promoted, changed as events.
- The whole build ships Apache-2.0. The verifier is also standalone (<500 lines, no core dependency), because evidence must be checkable without trusting us — and now so is the code that produced it.

## Operating Context

The working loop is a terminal, and the app is not privileged above it:

```bash
trazium login
trazium push                      # glob of YAMLs -> definitions (immutable hash)
trazium promote my-workflow --env prod
trazium runs --watch
trazium verify <run_id>           # CI-friendly exit codes
```

- **One write path.** Everything the CLI does, the `/v1` API does; everything the UI does goes through those same endpoints. The UI holds no route the API does not expose.
- The customer-facing CI recipe is GitHub Actions calling the CLI to push and promote on merge to main.
- Evidence work happens in two places: the run timeline in the app (a projection of the log, with a raw event table always available as a "Raw" tab) and the offline export handed to an auditor.
- Configuration lives in `~/.trazium/`; the CLI is distributed via GitHub Releases.

## Capabilities and Constraints

**Product surfaces at launch:** CLI + YAML are the interface. Web app (SSR) for auth, org/tenancy, run timelines and evidence, approvals, secrets/credentials management. Docs site. Marketing/landing site.

**Domains (confirmed):** the application at `trazium.app` (login at `trazium.app/login`), the marketing site at `trazium.ai`, the documentation at `trazium.dev`.

**Confirmed vocabulary — use these words, they are the product:** definition, `def_hash`, ref, promote, push, run, event, `seq`, chain, chain head, `prev_hash`, verify, canon/canonicalisation, payload, replay, approval, kill-switch, harness, policy, org, tenant, BYOK, scope (`read`/`write`/`deploy`/`admin`), environment.

**Governance vocabulary (M17, phase 3 — design against it, but mark it Planned on every public surface):** accountable (the named person answerable for a definition in an environment), RACI block, veto authority, AI system inventory, shadow AI, control (the unit mapped N:M onto frameworks), coverage, AIMS, competency. Frameworks named as a convergent control layer: EU AI Act, ISO/IEC 42001, GDPR, NIS2, DORA.

**What Trazium does not claim about certification.** Trazium is not certified, not certifiable on its own, and does not make anyone compliant. It produces the evidence that controls actually operated. Any surface that touches ISO/IEC 42001 says this plainly — an AIMS evidence pack that implies coverage it does not have fails the same honesty test as a fabricated customer logo.

**Node types:** triggers (webhook / cron / manual), logic (branch, loop, sandboxed JS transform), actions (HTTP, Slack, email, Google Sheets), LLM call (BYOK Anthropic/OpenAI/Azure), agent (bounded tool-use loop emitting `agent.decision`), approval (parks the run without holding a concurrency slot).

**Run lifecycle:** `pending → running → waiting_approval → completed | failed | cancelled`, derived from the log. Cancellation and pause are cooperative — a clean stop at the next checkpoint, never a kill. Every transition carries the human actor and a reason.

**Hard constraints that shape UI:**
- Secrets are write-only through the API: reads return metadata, never a value. There is no "reveal secret" affordance to design. The log records the reference `{{secrets.x}}`.
- Tenant isolation is enforced by Postgres RLS, below the application.
- Per-run limits are real and tiered (30 min, 10MB per step payload, 500 steps); a breach ends the run with an explanatory `run.failed {limit_exceeded}` event, which the UI must render as an explanation, not a generic crash.
- Payloads above a size threshold live in content-addressed object storage and are fetched lazily through signed URLs — evidence views must tolerate deferred/large payloads.

**Deliberate non-goals for launch (do not design around them as if they exist):**
- The visual editor is built in the application but is post-launch: YAML and the CLI are the launch interface, and the editor is marked Planned on every public surface. It edits the same definition and shows the YAML it produces — it is never a second source of truth.
- No self-serve billing. Early-access customers are invoiced by hand through Stripe Payment Links.
- No import from n8n / Flowise / Make; migration is concierge with an honest gap report.
- Policies, agent harness, kill-switch and export are phase 2 per `docs/architecture.md`.

**Undecided / unverified:**
- Auth provider: `docs/tech_stack.md` names better-auth; the application is built on WorkOS AuthKit. The application is the current truth; `tech_stack.md` needs correcting. Neither is presented as fact in public copy.
- Public launch date **4 November 2026** appears in the README; treat as internal until it is confirmed publishable. It is deliberately absent from every public surface.
- Pricing: a draft proposal lives in `frontend/landing/src/data/pricing.ts` with its positioning reasoning. The amounts are not decided and the page must not be published until they are confirmed.

## Brand Commitments

- **Name:** Trazium.
- **Binding visual commitment:** *ink-and-copper theme, ledger-style tables — the visual language must read as a record, not a dashboard.* This is a fixed constraint on all future design work, not a starting suggestion.
- **License stance is a brand position, not a footnote:** everything is Apache-2.0, and the verifier is independently checkable on top of that. Say so plainly wherever trust is being claimed.
- **Voice:** the existing docs are the voice of record — precise, unhedged, willing to name what was rejected and why ("no Redis", "no Kubernetes", "revisit only when the queue is measurably the bottleneck"). Claims are specific and falsifiable. Do not soften this into marketing register.

## Evidence on Hand

- **The mark is in the repository**, as a PNG set (`logo.png`, `apple-touch-icon.png`, `favicon-96x96.png`, `favicon.ico`, `web-app-manifest-*.png`) in each frontend's `public/`. There is no true vector of it yet, which is worth commissioning. Do not draw a substitute and present it as the brand.
- **Real, usable material:** the product's own artifacts — YAML definitions, CLI invocations, event/chain structure, `verify` semantics, the run FSM, the architecture and tech-stack documents in `docs/`.
- **The EU AI Act evidence checklist** is real, written and shipped: a 21-point field guide mapping Articles 9, 12, 14, 15, 26, 50 and 72–73 to testable engineering properties, served from `frontend/landing/src/assets/downloads/`.
- **Nothing else exists. Pre-launch.** No customers, no design partners, no testimonials, no logos-of-users, no benchmarks, no press, no uptime or performance numbers. None of these may be fabricated, placeholdered as if real, or implied through layout.
- The three frontends (`frontend/landing`, `frontend/app`, `frontend/docs-web`) are built. `DESIGN.md` records the visual system they share.

## Product Principles

1. **The record is the product.** If a surface cannot say which version ran, what it decided, and who supervised it, it is not finished. Evidence outranks aesthetics and outranks convenience.
2. **Verifiable over trustworthy.** Never ask the reader to trust Trazium where they could instead check. Show the hash, the chain, the exit code, the standalone verifier.
3. **Dev-native and enterprise-legible at once.** The terminal is the first-class interface, not a fallback — and the auditor who never opens it must still reach a defensible answer. Neither audience gets the degraded view.
4. **State what is not there.** The product is honest about non-goals, deferred work and rejected choices; the design must be too. No fabricated proof, no implied customers, no invented numbers.
5. **Few moving parts.** The engineering bias — boring where boring works, nothing a solo founder cannot operate at 3am — applies to the interface as well: no surface that exists only to look complete.

## Accessibility & Inclusion

No product-specific standard was established. Two established needs: the auditor/manager audience is non-technical, so evidence surfaces must be comprehensible without CLI fluency; and enterprise procurement in regulated sectors typically asks for WCAG conformance — treat AA as the working floor until a stricter standard is set.
