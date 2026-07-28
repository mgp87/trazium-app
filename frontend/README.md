# Frontends

Three surfaces, three domains, two Cloudflare products.

| Project | Domain | Stack | Deploys to |
| --- | --- | --- | --- |
| `landing` | trazium.ai | Astro 7 + Cloudflare adapter | Workers |
| `app` | trazium.app | TanStack Start + Nitro | Workers |
| `docs-web` | trazium.dev | Astro 7 + Starlight | Pages |

All three are English (unprefixed) and Spanish (`/es/`), English default.

---

## landing — trazium.ai

Marketing site, blog, EU AI Act checklist, pricing, legal.

```bash
cd frontend/landing
bun install
bun run dev                 # http://localhost:4321
bun run build
wrangler deploy -c dist/server/wrangler.json
```

Mostly prerendered. Three routes opt into the server with
`export const prerender = false`:

- `/blog` and `/blog/[slug]` — read from Postgres so posts and filters work
  without a rebuild
- `/api/checklist` and `/api/erasure` — form handlers
- `/downloads/eu-ai-act-checklist` — serves the print-ready document

### Before the first deploy

```bash
# Astro sessions need a KV namespace. Paste the id into wrangler.jsonc.
wrangler kv namespace create SESSION

wrangler secret put DATABASE_URL          # Neon, for the blog
wrangler secret put RESEND_API_KEY        # checklist + erasure email
wrangler secret put TURNSTILE_SECRET_KEY  # anti-bot on both forms
```

`PUBLIC_TURNSTILE_SITE_KEY` is a build-time public var; set it in the
Cloudflare dashboard or a `.env`. Without it the widget is simply not rendered
and the server skips verification — convenient locally, so do not forget it in
production.

### Blog database

The blog shares the schema the waitlist app already uses.

```bash
psql "$DATABASE_URL" -f db/init_blog.sql -f db/seed_blog.sql
```

`init_blog.sql` is idempotent. `seed_blog.sql` upserts the three founding
entries in both languages, and is safe to re-run. Posts are filtered by the
`language` column; `translation_key` links a post to its counterpart, which is
how the language switcher finds the right slug.

Without `DATABASE_URL` the blog renders an explicit empty state rather than
failing — deliberate, so a database outage does not take the marketing site
down with it.

---

## app — trazium.app

The logged-in application. **Not indexable**: `noindex` meta, `X-Robots-Tag`
in `public/_headers`, and `robots.txt` disallowing everything.

```bash
cd frontend/app
bun install
bun run dev                 # http://localhost:3000
bun run build
wrangler deploy
bun src/lib/canon.test.ts   # canonicalisation + validation self-check
```

### Secrets

```bash
wrangler secret put WORKOS_CLIENT_ID
wrangler secret put WORKOS_API_KEY
wrangler secret put WORKOS_REDIRECT_URI
wrangler secret put WORKOS_COOKIE_PASSWORD   # 32+ characters
wrangler secret put WORKOS_API_HOSTNAME
```

> In a `.env` file, quote `WORKOS_COOKIE_PASSWORD`. An unquoted `#` starts a
> comment and silently truncates the value, which AuthKit then rejects at boot
> with a confusing error.

### Libraries, and where they are actually used

| Package | Used for |
| --- | --- |
| Zod | Schemas at the API seam, workflow-definition validation, and form rules. `src/lib/schema.ts`, checked by `schema.test.ts` |
| Table | The runs table: sorting, column metadata, `aria-sort` |
| Virtual | The node picker's ranked results |
| Pacer | Debouncing the node search and the runs filter, which drives a router navigation |
| Hotkeys | `Mod+K` for the palette, `Escape`, `Mod+1/2/3` for editor panes |
| Form | The approval decision, validated by the Zod schema that also documents the rule |
| Highlight | The YAML pane and event payloads, tokens mapped onto the design palette |
| Query, Router, Start, Store, DB | Router and Start are load-bearing; Query backs the SSR integration |

Deliberately **not** wired up yet, so nothing pretends to work:

- **`@tanstack/ai`** — the assistant that builds workflows and reads logs is a
  real planned surface, but there is no backend to proxy a model call through,
  and putting a provider key in the browser is not a thing to ship. This is its
  home the moment `/v1` can serve it.
- **`@tanstack/markdown`** — nothing in the app renders markdown yet. It arrives
  with the assistant and with explainability reports.
- **Store / DB collections** — editor state lives in one component, so a store
  would be ceremony; DB collections want a real backend to sync against.

### No backend yet

`backend/` is a Cargo scaffold, so every screen runs on
`src/lib/api/fixtures.ts` behind the typed client in `src/lib/api/client.ts`.
Each client function names the `/v1` route it will call. When the Rust API
exists, replace the bodies in `client.ts` and nothing else moves.

Fixtures are deterministic on purpose — a seeded PRNG and one fixed epoch, no
`Math.random` and no `Date.now`. The app server-renders; random fixtures would
produce a different tree on the server than on the client and break hydration.

---

## docs-web — trazium.dev

```bash
cd frontend/docs-web
bun install
bun run dev
bun run build
wrangler pages deploy
```

Fully static, so it goes to Pages rather than Workers. Pages marked
**Planned** describe a specified but unshipped surface — keep that honest as
the backend lands.

---

## Shared design system

`DESIGN.md` at the repo root is normative for all three. The short version: deep blue ink ground, copper as the only metal,
verdigris and vermillion reserved for the result of a check, **zero radius and
zero shadow anywhere**, Archivo and Spline Sans Mono.

## Where the feature copy comes from

The landing features page mirrors the roadmap board. Anything the Rust core does
not implement yet is listed under a **Planned** marker rather than left out or
sold as shipping — keep that split in step as milestones land.

## Known gaps

- Prices in `landing/src/data/pricing.ts` are a **draft proposal** positioned
  against competitors. Review before publishing.
- **The legal pages are drafts and cannot go live as they stand.** They render a
  "pending legal review" notice and bracketed placeholders to visitors. To
  publish: supply the contracting/registered entity name, company number,
  registered address, VAT/CIF, the data-protection contact or DPO, and the
  governing law and courts — then delete the `reviewNotice` prop from
  `src/pages/{privacy,terms}.astro` and the two `/es/` twins.
- `CONTACT_URL` in `landing/src/i18n/index.ts` is `hello@trazium.ai`; confirm the
  mailbox exists before launch.
- The node library in the editor is far larger than the node types
  `docs/architecture.md` specifies. Each needs a Rust implementation, and the
  Python option in the code node has no runtime yet. Everything beyond the
  documented set is marked **Planned** on the public pages; keep that in step as
  the backend lands.
- `docs/backlog.md` still names better-auth in the M5 entry; the decision is
  WorkOS AuthKit and `docs/tech_stack.md` reflects it.
