/* The seam.

   Every screen reads through this module and nothing else. Today it resolves
   fixtures; when crates/api exists, each function becomes a fetch against the
   same /v1 route named in its comment and the rest of the app does not move.

   The UI calls the same endpoints the CLI does — there is no privileged
   internal route, so nothing may be added here that /v1 would not expose. */

import { z } from 'zod'
import { getLocale } from '#/paraglide/runtime'
import { fromFile, toYaml } from '../canon'
import { type RangeKey, resolveRange, within } from '../range'
import {
  activityHourSchema,
  alertEventSchema,
  alertRuleSchema,
  apiTokenSchema,
  boundarySchema,
  cassetteSchema,
  definitionSchema,
  environmentDefSchema,
  killSwitchSchema,
  logLineSchema,
  memberSchema,
  overviewSchema,
  parseResponse,
  policyRefSchema,
  policyViolationSchema,
  projectSchema,
  runEventSchema,
  runSchema,
  scheduleSchema,
  tenantLimitsSchema,
  verifyResultSchema,
  workflowDefinitionSchema,
  workflowRefSchema,
  workflowSchema,
} from '../schema'
import * as fx from './fixtures'
import { ApiError, api } from './http'
import { getProfile, inviteToOrganization, listInvitations, revokeInvitation } from './session'
import type {
  AlertChannel,
  AlertEvent,
  AlertMetric,
  AlertRule,
  ApiToken,
  Approval,
  Boundary,
  Capability,
  Cassette,
  Definition,
  DisarmChallenge,
  Environment,
  EnvironmentDef,
  Hash,
  KillSwitch,
  LogLine,
  LogQuery,
  Member,
  Org,
  OverviewStats,
  PermissionMatrix,
  PolicyRef,
  PolicyViolation,
  Project,
  Role,
  Run,
  RunEvent,
  Schedule,
  Secret,
  StepDetail,
  TenantLimits,
  TokenScope,
  TriggerKind,
  UsageRange,
  UsageReport,
  Uuid,
  VerifyResult,
  Viewer,
  Workflow,
  WorkflowDefinition,
  WorkflowRef,
} from './types'

/** Stand-in for network latency so loading states are real during development. */
const LATENCY_MS = 0

async function resolve<T>(value: T): Promise<T> {
  if (LATENCY_MS > 0) await new Promise((r) => setTimeout(r, LATENCY_MS))
  return value
}

/* Parse at the boundary. Today the input is a fixture and TypeScript already
   guarantees the shape, so this is a no-op safety net; the moment these become
   real HTTP responses it is the thing that turns a drifted backend into a loud
   failure at the edge instead of `undefined` three components deep. */
async function checked<T>(route: string, schema: z.ZodType<T>, value: unknown): Promise<T> {
  if (LATENCY_MS > 0) await new Promise((r) => setTimeout(r, LATENCY_MS))
  // Takes a value or a promise of one, so a fixture and a fetch read alike at
  // the call site and swapping one for the other is a one-line change.
  return parseResponse(route, schema, await value)
}

/* A run id from the API is a uuid; the fixtures use their own readable ids
   ("run_9f3a…"). Both kinds are in play until every screen is wired, and the
   shape of the id is the only honest way to tell which is which. */
const isRealRun = (id: string) =>
  /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(id)

export class NotFoundError extends Error {
  constructor(what: string) {
    super(`${what} not found`)
    this.name = 'NotFoundError'
  }
}

interface Me {
  org: { id: string; name: string; slug: string; plan: string }
  principal: { id: string; role?: Role }
}

/**
 * Who is looking, and where.
 *
 * Two sources, because the answer genuinely has two halves. WorkOS holds the
 * person — their name, their email, their picture — and is where they change
 * it, so a copy of ours would be a copy that goes stale. `/v1/me` holds what
 * this organisation says about them: which tenant, and which role. Neither
 * knows the other's half, and neither should.
 *
 * Both come back together because the shell needs both on every page, and
 * asking `/v1/me` twice for the two halves of one answer is a round trip the
 * page did not need to cost.
 */
export async function getMe(): Promise<{ org: Org; viewer: Viewer }> {
  const [profile, me] = await Promise.all([
    getProfile(),
    api.get('/v1/me') as Promise<unknown> as Promise<Me>,
  ])
  if (!profile) throw new NotFoundError('session')

  return {
    org: me.org,
    viewer: {
      /* Our own id for this person, not the WorkOS one: it is what every event
         in the log names, so it is the one worth showing beside a run. */
      id: me.principal.id,
      name: profile.name,
      email: profile.email,
      avatarUrl: profile.avatarUrl,
      /* An API key reaching this endpoint has scopes rather than a role. The
         app is the session plane, so this is a person — but a key is not
         nobody, and the least privileged reading is the safe one. */
      role: me.principal.role ?? 'auditor',
      orgId: me.org.id,
      orgName: me.org.name,
      joinedAt: profile.joinedAt,
      /* The browser's, because nothing stores one: a timezone somebody set on
         a screen we do not have would be a preference with nowhere to live. */
      timezone: Intl.DateTimeFormat().resolvedOptions().timeZone,
      locale: getLocale(),
    },
  }
}

/** The viewer alone, for a screen with no use for the organisation row. */
export async function getViewer(): Promise<Viewer> {
  return (await getMe()).viewer
}

/** The organisation alone. A session is in exactly one at a time. */
export async function getOrg(): Promise<Org> {
  return (await getMe()).org
}

/**
 * PATCH /v1/org — rename the organisation.
 *
 * The slug does not follow the name: it is in URLs people have bookmarked and
 * in the tokens they have issued, and a rename is not a reason to break
 * either.
 */
export async function renameOrg(name: string): Promise<{ name: string }> {
  return (await api.patch('/v1/org', { name })) as { name: string }
}

/** GET /v1/members — everybody in this organisation. */
export const listMembers = (): Promise<Member[]> =>
  checked('GET /v1/members', z.array(memberSchema), api.get('/v1/members'))

/** GET /v1/tokens — real. Session plane: an API key cannot reach this. */
export const listTokens = (): Promise<ApiToken[]> =>
  checked('GET /v1/tokens', z.array(apiTokenSchema), api.get('/v1/tokens'))

/** GET /v1/org/limits — what the plan allows, and where this month stands. */
export const getLimits = (): Promise<TenantLimits> =>
  checked(
    'GET /v1/org/limits',
    tenantLimitsSchema as unknown as z.ZodType<TenantLimits>,
    api.get('/v1/org/limits'),
  )

/** GET /v1/overview */
export const getOverview = (scope?: Scope): Promise<OverviewStats> =>
  checked(
    'GET /v1/overview',
    overviewSchema as unknown as z.ZodType<OverviewStats>,
    api.get(`/v1/overview${scoped(scope)}`),
  )

/** GET /v1/overview/activity — twenty-four hours, quiet ones included. */
export const getActivity = (scope?: Scope) =>
  checked(
    'GET /v1/overview/activity',
    z.array(activityHourSchema),
    api.get(`/v1/overview/activity${scoped(scope)}`),
  )

/** GET /v1/environments — the organisation's ordered pipeline. */
export const listEnvironments = (): Promise<EnvironmentDef[]> =>
  checked('GET /v1/environments', z.array(environmentDefSchema), api.get('/v1/environments'))

/** GET /v1/workflows/:slug/refs — every stage, including the empty ones. */
export const listRefs = (slug: string): Promise<WorkflowRef[]> =>
  checked(
    `GET /v1/workflows/${slug}/refs`,
    z.array(workflowRefSchema),
    api.get(`/v1/workflows/${slug}/refs`),
  )

/**
 * The scope of one request. A project narrows every list to its workflows;
 * `null` — or nothing — is the whole organisation. The URL decides: project
 * routes pass their layout's project, org routes pass nothing.
 */
export type Scope = Project | null | undefined

/** A scope as the query string the API takes, or nothing at all. */
const scoped = (scope: Scope): string => (scope ? `?project=${encodeURIComponent(scope.slug)}` : '')

/** The membership predicate for a scope, in the shape the fixtures take. */
function inScopeOf(scope: Scope): (slug: string) => boolean {
  if (!scope) return () => true
  const slugs = new Set(scope.workflows)
  return (slug) => slugs.has(slug)
}

/**
 * GET /v1/workflows — every workflow, with what is live and how it has run.
 *
 * The project narrows server-side rather than here: a project is a column on
 * the workflow, so the filter belongs where the rows are.
 */
export const listWorkflows = (scope?: Scope): Promise<Workflow[]> =>
  checked(
    'GET /v1/workflows',
    z.array(workflowSchema) as unknown as z.ZodType<Workflow[]>,
    api.get(`/v1/workflows${scoped(scope)}`),
  )

/** Every workflow, ignoring the scope. For pickers that must offer them all. */
export const listAllWorkflows = (): Promise<Workflow[]> => listWorkflows()

/** GET /v1/workflows/:slug */
export const getWorkflow = (slug: string): Promise<Workflow> =>
  checked(
    `GET /v1/workflows/${slug}`,
    workflowSchema as unknown as z.ZodType<Workflow>,
    api.get(`/v1/workflows/${slug}`),
  )

/** GET /v1/definitions */
export async function listDefinitions(): Promise<Definition[]> {
  /* The API calls it `defHash` everywhere a run also names one; this type has
     called it `hash` since before there was an API. Renaming either would
     churn the other for nothing, so the seam maps it — which is what a seam is
     for. */
  const rows = (await api.get('/v1/definitions')) as Array<Record<string, unknown>>
  return checked(
    'GET /v1/definitions',
    z.array(definitionSchema),
    rows.map(({ defHash, ...rest }) => ({ ...rest, hash: defHash })),
  )
}

export interface RunQuery {
  workflow?: string
  env?: string
  state?: string
  search?: string
  /** Preset window over startedAt. Omitted means every run in retention. */
  range?: RangeKey
  /** Only read when `range` is 'custom'. Dates, not instants. */
  from?: string
  to?: string
}

/** GET /v1/runs */
export async function listRuns(query: RunQuery = {}, scope?: Scope): Promise<Run[]> {
  const q = query.search?.trim().toLowerCase()
  const scoped = inScopeOf(scope)
  /* Resolved against the fixture epoch, not the wall clock: the demo data is
     pinned there, and "last 24 hours" of real time would be empty. The real
     client resolves against the server's now. */
  const window = resolveRange(query.range ?? 'all', fx.EPOCH, {
    from: query.from,
    to: query.to,
  })
  const live = (await api.get(
    `/v1/runs?${new URLSearchParams({
      ...(query.workflow && query.workflow !== 'all' ? { workflow: query.workflow } : {}),
      ...(query.env && query.env !== 'all' ? { env: query.env } : {}),
      ...(query.state && query.state !== 'all' ? { state: query.state } : {}),
      limit: '200',
    })}`,
  )) as unknown[]

  /* Fixture runs still exist for the screens the runtime has not reached, and
     a free-text search the API does not implement yet is applied here. Both
     go when F-021 and the search endpoint land. */
  const rows = fx.RUNS.filter((r) => {
    if (!scoped(r.workflow)) return false
    if (!within(r.startedAt, window)) return false
    if (query.workflow && query.workflow !== 'all' && r.workflow !== query.workflow) return false
    if (query.env && query.env !== 'all' && r.env !== query.env) return false
    if (query.state && query.state !== 'all' && r.state !== query.state) return false
    if (q && !r.id.toLowerCase().includes(q) && !r.workflowName.toLowerCase().includes(q)) {
      return false
    }
    return true
  }).sort((a, b) => Date.parse(b.startedAt) - Date.parse(a.startedAt))

  const all = [...(live as Run[]), ...rows].filter(
    (r) => !q || r.id.toLowerCase().includes(q) || r.workflowName.toLowerCase().includes(q),
  )
  return checked('GET /v1/runs', z.array(runSchema), all)
}

/** GET /v1/runs/:id */
export async function getRun(id: string): Promise<Run> {
  if (isRealRun(id)) return checked(`GET /v1/runs/${id}`, runSchema, api.get(`/v1/runs/${id}`))
  const run = fx.RUNS.find((r) => r.id === id)
  if (!run) throw new NotFoundError(`run ${id}`)
  return checked(`GET /v1/runs/${id}`, runSchema, run)
}

/** POST /v1/runs — start one. Returns as soon as the run exists, not when it
    finishes: the caller watches it from the list or the timeline. */
export async function startRun(input: {
  workflow: string
  env?: string
  input?: Record<string, unknown>
  /** Inject faults by node for a test run: { score: 'timeout' }. */
  faults?: Record<string, string>
}): Promise<Run> {
  return checked('POST /v1/runs', runSchema, api.post('/v1/runs', input))
}

/* Interventions. All three ask rather than kill: the engine stops at its next
   checkpoint — between steps, and inside an agent also between loop iterations
   — so a run never dies halfway through something.

   A reason is required for the two that stop work, and the API refuses without
   one. It is not politeness: "somebody stopped this run in March" is not an
   answer anybody can act on a year later, and the reason goes into the chain
   with the actor, which is what makes an intervention evidence. Resuming needs
   none — letting work carry on requires no defence. */

export async function cancelRun(id: string, reason: string): Promise<Run> {
  return checked(
    `POST /v1/runs/${id}/cancel`,
    runSchema,
    api.post(`/v1/runs/${id}/cancel`, { reason }),
  )
}

export async function pauseRun(id: string, reason: string): Promise<Run> {
  return checked(
    `POST /v1/runs/${id}/pause`,
    runSchema,
    api.post(`/v1/runs/${id}/pause`, { reason }),
  )
}

/* ------------------------------------------------------- human-in-command

   A kill-switch stops a scope and keeps it stopped; a boundary is a line no
   workflow can lower. Both need `admin` to change and `read` to see, because
   an organisation that cannot see what is stopped cannot act on it. */

export async function listSwitches(): Promise<KillSwitch[]> {
  return checked('GET /v1/killswitch', z.array(killSwitchSchema), api.get('/v1/killswitch'))
}

export async function engageSwitch(input: {
  scope: 'org' | 'env' | 'workflow'
  target?: string
  reason: string
}): Promise<KillSwitch> {
  return checked('POST /v1/killswitch', killSwitchSchema, api.post('/v1/killswitch', input))
}

/** Without a token this proposes and returns one; with it, it releases. */
export async function disarmSwitch(
  id: string,
  body: { token?: string; reason?: string },
): Promise<{ confirm?: DisarmChallenge; disarmed?: boolean }> {
  return api.post(`/v1/killswitch/${id}/disarm`, body) as Promise<{
    confirm?: DisarmChallenge
    disarmed?: boolean
  }>
}

export async function listBoundaries(): Promise<Boundary[]> {
  return checked('GET /v1/boundaries', z.array(boundarySchema), api.get('/v1/boundaries'))
}

export async function addBoundary(input: {
  nodeKind: string
  matches?: string
  reason: string
}): Promise<Boundary> {
  return checked('POST /v1/boundaries', boundarySchema, api.post('/v1/boundaries', input))
}

export async function removeBoundary(id: string): Promise<void> {
  await api.del(`/v1/boundaries/${id}`)
}

/** GET /v1/runs/:id/export — the chain as JSONL, or the whole bundle. */
export async function exportRun(
  id: string,
  format: 'jsonl' | 'bundle',
): Promise<{ contentType: string; base64: string }> {
  const query = format === 'bundle' ? '?format=bundle' : ''
  return api.file(`/v1/runs/${id}/export${query}`)
}

/* Cassettes: a recorded run, replayed without touching the world. Recorded
   from a completed run, and replayed by starting a run with mode: cassette. */

export async function saveCassette(runId: string, name: string): Promise<Cassette> {
  return checked(
    `POST /v1/runs/${runId}/cassette`,
    cassetteSchema,
    api.post(`/v1/runs/${runId}/cassette`, { name }),
  )
}

/** GET /v1/workflows/:slug/policies — which policy is active per environment. */
export async function listPolicies(workflow: string): Promise<PolicyRef[]> {
  return checked(
    `GET /v1/workflows/${workflow}/policies`,
    z.array(policyRefSchema),
    api.get(`/v1/workflows/${workflow}/policies`),
  )
}

export async function listPolicyViolations(workflow: string): Promise<PolicyViolation[]> {
  return checked(
    `GET /v1/workflows/${workflow}/policies/violations`,
    z.array(policyViolationSchema),
    api.get(`/v1/workflows/${workflow}/policies/violations`),
  )
}

export async function listCassettes(workflow?: string): Promise<Cassette[]> {
  const query = workflow ? `?workflow=${encodeURIComponent(workflow)}` : ''
  return checked('GET /v1/cassettes', z.array(cassetteSchema), api.get(`/v1/cassettes${query}`))
}

export async function resumeRun(id: string): Promise<Run> {
  return checked(`POST /v1/runs/${id}/resume`, runSchema, api.post(`/v1/runs/${id}/resume`, {}))
}

/** GET /v1/runs/:id/events — the raw view's source. */
export async function listEvents(id: string): Promise<RunEvent[]> {
  if (!isRealRun(id)) {
    return checked(
      `GET /v1/runs/${id}/events`,
      z.array(runEventSchema) as unknown as z.ZodType<RunEvent[]>,
      fx.eventsFor(await getRun(id)),
    )
  }

  /* Paginated by seq. A raw view that stops at the first page is a raw view
     that lies about the log, so it follows the cursor to the end. */
  const events: unknown[] = []
  let after = 0
  for (;;) {
    const page = (await api.get(`/v1/runs/${id}/events?after=${after}&limit=500`)) as {
      events: unknown[]
      nextAfter: number | null
    }
    events.push(...page.events)
    if (page.nextAfter === null) break
    after = page.nextAfter
  }
  return checked(
    `GET /v1/runs/${id}/events`,
    z.array(runEventSchema) as unknown as z.ZodType<RunEvent[]>,
    events,
  )
}

/** POST /v1/runs/:id/verify — recompute the chain, and the payload hashes. */
export async function verifyRun(id: string): Promise<VerifyResult> {
  return checked(
    `POST /v1/runs/${id}/verify`,
    verifyResultSchema as unknown as z.ZodType<VerifyResult>,
    isRealRun(id) ? api.post(`/v1/runs/${id}/verify`) : fx.verifyFor(await getRun(id)),
  )
}

/**
 * GET /v1/approvals — what is waiting on a person, oldest first.
 *
 * Only what the API answers. The demonstration rows that used to be blended in
 * went when the endpoint became real: a count in the sidebar that includes
 * three approvals nobody can decide is a number that teaches people to ignore
 * the badge.
 */
export async function listApprovals(scope?: Scope): Promise<Approval[]> {
  const waiting = (await api.get('/v1/approvals')) as Array<Record<string, unknown>>
  /* The API answers with the run and the seq that identify a decision; the
     screen has always spoken of a workflow and a node. Mapped here, which is
     what a seam is for. */
  const live = waiting.map((a) => ({
    runId: a.runId as string,
    seq: a.seq as number,
    workflow: a.workflow as string,
    workflowName: a.workflow as string,
    env: a.env as string,
    node: a.node as string,
    question: a.question as string,
    requestedAt: a.requestedAt as string,
    waitingMs: a.waitingMs as number,
    summary: a.summary as string,
  })) as Approval[]

  return live.filter((a) => inScopeOf(scope)(a.workflow))
}

/** POST /v1/approvals/:run/:seq — the decision, and the run resumes.

    A comment is not decoration: it is what the event carries beside the actor,
    and what somebody reading the chain a year later has to go on. */
export async function decideApproval(
  runId: string,
  seq: number,
  decision: 'granted' | 'denied',
  comment = '',
): Promise<void> {
  await api.post(`/v1/approvals/${runId}/${seq}`, { decision, comment })
}

/**
 * The names a definition may reference, and nothing that could rebuild a value.
 *
 * Two endpoints, one list: `/v1/secrets` holds what the workspace set and
 * `/v1/credentials` what a provider issued, and a definition referencing
 * `{{secrets.x}}` does not care which it was. Both are stored per environment,
 * so the rows are folded by name — "this name is set in prod and staging" is
 * the sentence the promotion check answers with, and one row per environment
 * would make a screen that reads like a list of duplicates.
 *
 * There is no endpoint that returns a value, so there is none anybody can be
 * tricked into calling.
 */
export async function listSecrets(): Promise<Secret[]> {
  const [secrets, credentials] = (await Promise.all([
    api.get('/v1/secrets'),
    api.get('/v1/credentials'),
  ])) as Array<Array<Record<string, unknown>>>

  const byName = new Map<string, Secret>()
  for (const [kind, rows] of [
    ['secret', secrets],
    ['credential', credentials],
  ] as const) {
    for (const row of rows) {
      const name = row.name as string
      const found = byName.get(name)
      const updatedAt = row.updatedAt as string
      const lastUsedAt = (row.lastUsedAt as string | null) ?? null
      if (found) {
        found.setIn.push(row.env as Environment)
        /* The newest write and the newest use, across the environments this
           name is set in: a screen showing the oldest would look like the
           secret is stale when only one stage's copy is. */
        if (updatedAt > found.updatedAt) {
          found.updatedAt = updatedAt
          found.updatedBy = row.updatedBy as string
        }
        if (lastUsedAt && (!found.lastUsedAt || lastUsedAt > found.lastUsedAt)) {
          found.lastUsedAt = lastUsedAt
        }
        continue
      }
      byName.set(name, {
        name,
        kind,
        provider: (row.provider as string | null) ?? undefined,
        referencedBy: [],
        lastUsedAt,
        updatedAt,
        updatedBy: row.updatedBy as string,
        setIn: [row.env as Environment],
      })
    }
  }
  return [...byName.values()].sort((a, b) => a.name.localeCompare(b.name))
}

/** PUT /v1/secrets/:name — set it, or rotate it. The value is written and
    never read back; rotating is the same call. */
export async function setSecret(name: string, env: string, value: string): Promise<void> {
  await api.put(`/v1/secrets/${name}`, { env, value })
}

/** DELETE /v1/secrets/:name */
export async function deleteSecret(name: string): Promise<void> {
  await api.del(`/v1/secrets/${name}`)
}

/**
 * The working copy the editor opens with. GET /v1/workflows/:slug/draft
 *
 * A workflow that has only ever been pushed has no draft — its graph is a
 * version, not a working copy. The editor opens on what is live in that case,
 * and falls back to an empty graph for a container created with neither.
 */
export async function getDefinitionDraft(slug: string): Promise<WorkflowDefinition> {
  try {
    return parseResponse(
      `GET /v1/workflows/${slug}/draft`,
      workflowDefinitionSchema as unknown as z.ZodType<WorkflowDefinition>,
      await api.get(`/v1/workflows/${slug}/draft`),
    )
  } catch (error) {
    if (!(error instanceof ApiError) || error.status !== 404) throw error
  }

  const wf = await getWorkflow(slug)
  const live = Object.values(wf.refs)[0]
  if (live) return getDefinition(live)
  /* The slug, not the name: a definition's `name` is slug-shaped, and it is
     what the workflow will be called when this graph is first pushed. */
  return { version: 1, name: wf.slug, nodes: [], edges: [] }
}

/** PUT /v1/workflows/:slug/draft — saves without promoting anything. */
export async function saveDefinitionDraft(slug: string, def: WorkflowDefinition): Promise<number> {
  const saved = (await api.put(`/v1/workflows/${slug}/draft`, def)) as { revision: number }
  return saved.revision
}

export interface Webhook {
  workflow: string
  env: string
  url: string
  secret: string | null
  createdBy: string
  createdAt: string
  lastCalledAt: string | null
}

/** GET /v1/workflows/:slug/hooks — the URLs the outside world can call. */
export const listWebhooks = async (slug: string): Promise<Webhook[]> =>
  (await api.get(`/v1/workflows/${slug}/hooks`)) as unknown as Webhook[]

/** PUT /v1/workflows/:slug/hooks/:env — create, or rotate. Rotating is the same
    call: the previous URL stops working immediately. */
export const createWebhook = async (slug: string, env: string): Promise<Webhook> =>
  (await api.put(`/v1/workflows/${slug}/hooks/${env}`)) as unknown as Webhook

export interface ScheduleOf {
  env: string
  cron: string
  enabled: boolean
  /** Computed by the parser that does the firing, so the screen and the
      scheduler cannot promise different times. */
  nextRuns: string[]
  lastRunAt: string | null
}

/** GET /v1/workflows/:slug/schedule */
export const getSchedule = async (slug: string): Promise<ScheduleOf[]> =>
  (await api.get(`/v1/workflows/${slug}/schedule`)) as unknown as ScheduleOf[]

/** GET /v1/usage/slots — how busy this organisation is, and how busy it may be.

    The same numbers the queue enforces, read from the same place, so the header
    counter is never a different truth from what the workers are doing. */
export async function getSlots(): Promise<{
  running: number
  queued: number
  concurrency: number
}> {
  return checked(
    'GET /v1/usage/slots',
    z.object({
      running: z.number().int().nonnegative(),
      queued: z.number().int().nonnegative(),
      concurrency: z.number().int().positive(),
    }),
    api.get('/v1/usage/slots'),
  )
}

/**
 * GET /v1/usage?range= — what actually ran, counted from rows.
 *
 * A project scope narrows the slices here; the totals stay the
 * organisation's, because a number labelled "runs this week" that quietly
 * meant "in this project" is the kind of figure that ends up in a board pack.
 */
export async function getUsage(range: UsageRange = '7d', scope?: Scope): Promise<UsageReport> {
  const report = (await api.get(`/v1/usage?range=${range}`)) as unknown as UsageReport
  if (!scope) return report

  const mine = inScopeOf(scope)
  return { ...report, byWorkflow: report.byWorkflow.filter((s) => mine(s.key)) }
}

/**
 * GET /v1/logs — events across every run, newest first.
 *
 * Paginated by position rather than offset, and followed to the limit the
 * caller asked for: the screen filters and virtualises a window of the log in
 * the browser, so it wants the window whole rather than a page at a time.
 *
 * A project scope narrows to its workflows here, because the API has no notion
 * of a project yet — one round trip, filtered on arrival, rather than one
 * request per workflow.
 */
export async function listLogs(query: LogQuery = {}, scope?: Scope): Promise<LogLine[]> {
  const want = query.limit ?? 1000
  const lines: unknown[] = []
  let before: string | null = null

  while (lines.length < want) {
    const params = new URLSearchParams({
      ...(query.q ? { q: query.q } : {}),
      ...(query.workflow && query.workflow !== 'all' ? { workflow: query.workflow } : {}),
      ...(query.env && query.env !== 'all' ? { env: query.env } : {}),
      ...(query.type ? { type: query.type } : {}),
      ...(query.divergedOnly ? { divergedOnly: 'true' } : {}),
      ...(before ? { before } : {}),
      limit: String(Math.min(1000, want - lines.length)),
    })
    const page = (await api.get(`/v1/logs?${params}`)) as {
      lines: unknown[]
      nextBefore: string | null
    }
    lines.push(...page.lines)
    if (page.nextBefore === null) break
    before = page.nextBefore
  }

  const parsed = await checked(
    'GET /v1/logs',
    z.array(logLineSchema) as unknown as z.ZodType<LogLine[]>,
    lines,
  )
  return parsed.filter((l) => inScopeOf(scope)(l.workflow))
}

/** GET /v1/definitions/:hash — the graph a run executed, not the current draft. */
export async function getDefinition(hash: string): Promise<WorkflowDefinition> {
  /* A full digest is a real version; anything shorter is a fixture's elided
     display hash, and the screens still on fixtures pass those. */
  if (!/^[0-9a-f]{64}$/.test(hash)) return resolve(fx.definitionFor(hash))
  const stored = (await api.get(`/v1/definitions/${hash}`)) as { content: unknown }
  return fromFile(stored.content)
}

/** POST /v1/definitions — the push. Idempotent by hash: the same content is
    the same version, whether it arrives from here or from `trazium push`. */
export async function pushDefinition(
  def: WorkflowDefinition,
): Promise<{ hash: Hash; created: boolean }> {
  /* YAML, not JSON: the file a customer would commit is the artifact, and
     sending anything else would mean the UI pushes a shape no reviewer ever
     sees. The server parses both and hashes the same either way. */
  const stored = (await api.post('/v1/definitions', toYaml(def), 'application/yaml')) as {
    defHash: string
    createdAt: string
  }
  return { hash: stored.defHash, created: true }
}

/** PUT /v1/workflows/:slug/refs/:env — move the pointer. */
export async function promoteRef(slug: string, env: string, hash: Hash): Promise<WorkflowRef> {
  const moved = await api.put(`/v1/workflows/${slug}/refs/${env}`, { defHash: hash })
  return parseResponse(`PUT /v1/workflows/${slug}/refs/${env}`, workflowRefSchema, moved)
}

/**
 * POST /v1/runs/:id/replay — run it again from the step that broke.
 *
 * A new run, not an edit of the old one: the failure stays in the log exactly
 * as it happened, and what the replay does not re-execute it carries, each
 * carried step naming the parent seq its result came from.
 */
export async function replayRun(runId: string, fromSeq: number): Promise<Run> {
  const child = await api.post(`/v1/runs/${runId}/replay`, { fromSeq })
  return parseResponse(`POST /v1/runs/${runId}/replay`, runSchema, child)
}

/** GET /v1/runs?parent=:id — the replays of one run, newest first. */
export async function listReplays(runId: string): Promise<Run[]> {
  if (!isRealRun(runId)) return resolve(fx.RUNS.filter((r) => r.parentRunId === runId))
  const rows = (await api.get(`/v1/runs?parent=${runId}`)) as unknown[]
  return checked(
    `GET /v1/runs?parent=${runId}`,
    z.array(runSchema) as unknown as z.ZodType<Run[]>,
    rows,
  )
}

/**
 * One step's input, output and events.
 *
 * There is no endpoint for this and there should not be: the chain already
 * holds it. `step.started` carries what the step was given and how it was
 * configured, `step.completed` what it produced, and every event in between
 * names the same node. Folding here rather than serving a projection means the
 * panel can only ever show what an auditor walking the log would see.
 *
 * A payload above the inline limit is not in the event, only its hash — those
 * are fetched on demand, and only for the step somebody actually opened.
 */
export async function getStepDetail(runId: string, node: string): Promise<StepDetail> {
  if (!isRealRun(runId)) return resolve(fx.stepDetail(await getRun(runId), node))

  const events = (await listEvents(runId)).filter((e) => e.node === node)
  const started = events.find((e) => e.type === 'step.started')
  const ended = [...events]
    .reverse()
    .find((e) => e.type === 'step.completed' || e.type === 'step.failed')

  const [input, output] = await Promise.all([payloadOf(started), payloadOf(ended)])
  return { node, input, output, events }
}

/**
 * GET /v1/payloads/:hash — a payload too big to travel with its event.
 *
 * Above the inline limit the row keeps only the hash, so a view that reads
 * `event.payload` alone shows an empty object for exactly the payloads most
 * worth looking at. Content addressed, so it is immutable and cacheable.
 */
export async function getPayload(hash: string): Promise<Record<string, unknown> | null> {
  const body = await api.get(`/v1/payloads/${hash}`)
  return typeof body === 'object' && body !== null ? (body as Record<string, unknown>) : null
}

/** An event's payload, from the event itself or from the store it spilled to. */
async function payloadOf(event?: RunEvent): Promise<Record<string, unknown> | null> {
  if (!event) return null
  if (event.payload) return event.payload
  return event.payloadBytes > 0 ? getPayload(event.payloadHash) : null
}

/* ---------------------------------------------------------------- projects

   A project is the unit of ownership: workflows file under one, people are
   granted a role in one. The slug is identity and never follows a rename —
   links, bookmarks and the scope this application remembers between visits all
   point at it. */

/** GET /v1/projects */
export const listProjects = (): Promise<Project[]> =>
  checked(
    'GET /v1/projects',
    z.array(projectSchema) as unknown as z.ZodType<Project[]>,
    api.get('/v1/projects'),
  )

/** POST /v1/projects */
export async function createProject(input: {
  name: string
  description: string
  tag: string
  memberIds: Uuid[]
}): Promise<Project> {
  /* The role somebody holds in a project starts as the one they hold in the
     organisation. A grant narrows from there; it never widens. */
  const org = await listMembers()
  return checked(
    'POST /v1/projects',
    projectSchema as unknown as z.ZodType<Project>,
    api.post('/v1/projects', {
      name: input.name.trim(),
      description: input.description.trim(),
      tag: input.tag.trim(),
      members: input.memberIds.map((memberId) => ({
        memberId,
        role: org.find((mem) => mem.id === memberId)?.role ?? 'developer',
      })),
      ownerId: input.memberIds[0] ?? null,
    }),
  )
}

/** PATCH /v1/projects/:id */
export const updateProject = (
  id: string,
  patch: {
    name?: string
    description?: string
    tag?: string
    ownerId?: Uuid | null
    workflows?: string[]
  },
): Promise<Project> =>
  checked(
    `PATCH /v1/projects/${id}`,
    projectSchema as unknown as z.ZodType<Project>,
    api.patch(`/v1/projects/${id}`, patch),
  )

/** DELETE /v1/projects/:id — the workflows survive; they stop being filed. */
export async function deleteProject(id: string): Promise<void> {
  await api.del(`/v1/projects/${id}`)
}

/** PUT /v1/projects/:id/members */
export async function setProjectMembers(
  id: string,
  members: { memberId: Uuid; role: Role; title?: string }[],
): Promise<void> {
  await api.put(`/v1/projects/${id}/members`, members)
}

/* ------------------------------------------------------------------ alerts

   A rule is a metric, a window, a line and somewhere to say so. The evaluator
   runs on the server's tick; everything here writes rules down and reads
   firings back. */

/**
 * GET /v1/alerts/rules
 *
 * An org-wide rule names no workflow and therefore belongs to every scope:
 * narrowing it out would hide the divergence alert from exactly the project
 * that needed to see it. The API applies that rule, not this.
 */
export const listAlertRules = (scope?: Scope): Promise<AlertRule[]> =>
  checked(
    'GET /v1/alerts/rules',
    z.array(alertRuleSchema) as unknown as z.ZodType<AlertRule[]>,
    api.get(`/v1/alerts/rules${scoped(scope)}`),
  )

/** GET /v1/alerts/events — newest first. */
export const listAlertEvents = (): Promise<AlertEvent[]> =>
  checked(
    'GET /v1/alerts/events',
    z.array(alertEventSchema) as unknown as z.ZodType<AlertEvent[]>,
    api.get('/v1/alerts/events'),
  )

/** POST /v1/alerts/rules */
export const createAlertRule = (input: {
  name: string
  metric: AlertMetric
  threshold: number
  windowMinutes: number
  workflows: string[]
  environments: string[]
  channel: AlertChannel
  target: string
}): Promise<AlertRule> =>
  checked(
    'POST /v1/alerts/rules',
    alertRuleSchema as unknown as z.ZodType<AlertRule>,
    api.post('/v1/alerts/rules', input),
  )

/**
 * PATCH /v1/alerts/rules/:id
 *
 * Silencing writes `alert.rule.updated` into the organisation's chain with
 * who did it, because an alert nobody hears is indistinguishable from one that
 * never fired.
 */
export async function setAlertRuleEnabled(id: string, enabled: boolean): Promise<void> {
  await api.patch(`/v1/alerts/rules/${id}`, { enabled })
}

/** DELETE /v1/alerts/rules/:id — the rule, and the firings it produced. */
export async function deleteAlertRule(id: string): Promise<void> {
  await api.del(`/v1/alerts/rules/${id}`)
}

/** DELETE /v1/alerts/events/:id */
export async function deleteAlert(id: string): Promise<void> {
  await api.del(`/v1/alerts/events/${id}`)
}

/** DELETE /v1/alerts/events — clears the list, not the rules. */
export async function clearAlerts(): Promise<void> {
  await api.del('/v1/alerts/events')
}

/** POST /v1/alerts/events/ack — acknowledge everything currently unread. */
export async function acknowledgeAllAlerts(): Promise<void> {
  await api.post('/v1/alerts/events/ack')
}

/** POST /v1/alerts/events/:id/ack — not a delete: the firing stays. */
export async function acknowledgeAlert(id: string): Promise<void> {
  await api.post(`/v1/alerts/events/${id}/ack`)
}

/**
 * GET /v1/schedules — every cron entry in the organisation.
 *
 * Not authored, reconciled: a promoted definition with a `trigger.cron` node
 * has a schedule and one that loses the node stops having one within the
 * minute. Timing is part of the version, so there is nothing here that creates
 * a schedule — promoting a definition promotes its timing too.
 */
export const listSchedules = (scope?: Scope): Promise<Schedule[]> =>
  checked(
    'GET /v1/schedules',
    z.array(scheduleSchema) as unknown as z.ZodType<Schedule[]>,
    api.get(`/v1/schedules${scoped(scope)}`),
  )

/**
 * PATCH /v1/schedules/:id — pause an entry, or let it run again.
 *
 * The one operational fact about a schedule. Reconciling leaves it alone, so
 * an entry paused at 3am stays paused through the next deploy.
 */
export async function setScheduleEnabled(id: string, enabled: boolean): Promise<void> {
  await api.patch(`/v1/schedules/${id}`, { enabled })
}

/** GET /v1/org/permissions — the capability matrix the admin screen renders. */
export const getPermissions = (): Promise<PermissionMatrix> => resolve(fx.PERMISSIONS)

/** PUT /v1/org/permissions */
export async function setCapabilityRoles(capability: Capability, roles: Role[]): Promise<void> {
  fx.PERMISSIONS[capability] = roles
}

/**
 * PATCH /v1/members/:id — change what somebody may do.
 *
 * An organisation always has an owner and only an owner grants ownership, so
 * some of these are refused. The API is where those rules live; this only
 * carries the answer back.
 */
export async function setMemberRole(id: string, role: Role): Promise<Member> {
  const updated = await api.patch(`/v1/members/${id}`, { role })
  return parseResponse(`PATCH /v1/members/${id}`, memberSchema, updated)
}

/** DELETE /v1/members/:id — end a membership. The person's record stays. */
export async function removeMember(id: string): Promise<void> {
  await api.del(`/v1/members/${id}`)
}

/**
 * An invitation, which is WorkOS's rather than ours.
 *
 * A person has to exist as an identity before they can be a member of
 * anything, so this is not a row we write — the membership appears when they
 * accept and sign in, carrying the role the invitation named.
 */
export async function inviteMember(input: {
  email: string
  role: Exclude<Role, 'owner'>
}): Promise<void> {
  await inviteToOrganization({ data: input })
}

export const listPendingInvitations = () => listInvitations()

export async function cancelInvitation(id: string): Promise<void> {
  await revokeInvitation({ data: { id } })
}

/** POST /v1/org/tokens — the only moment the secret half exists. */
export async function createToken(input: {
  name: string
  scopes: TokenScope[]
  kind: 'api' | 'mcp'
  expiresInDays: number | null
}): Promise<{ token: ApiToken; secret: string }> {
  /* The secret comes back from this one call and from nowhere else — the
     server keeps an argon2 hash and the prefix, so no later request can
     produce it again. */
  const issued = (await api.post('/v1/tokens', {
    name: input.name.trim(),
    scopes: input.scopes,
    kind: input.kind,
    expiresInDays: input.expiresInDays,
  })) as { token: unknown; secret: string }

  return {
    token: parseResponse('POST /v1/tokens', apiTokenSchema, issued.token),
    secret: issued.secret,
  }
}

/** DELETE /v1/org/tokens/:id */
export async function revokeToken(id: string): Promise<void> {
  // Takes effect on the next request that presents the key, not at the end of
  // some cache window.
  await api.del(`/v1/tokens/${id}`)
}

/**
 * Set a name in every environment it can be set in.
 *
 * A secret goes to `PUT /v1/secrets/:name` once per environment and a
 * credential to `POST /v1/credentials`, because a provider key is checked
 * against the provider before it is stored and a workspace secret has nobody
 * to check it with. Draft is left out: it is not somewhere anything is
 * promoted into.
 *
 * Set everywhere until somebody scopes it down. The alternative — set nowhere
 * until somebody picks — means the first promotion after adding a secret is
 * refused for a secret that was, in every sense a person meant, added.
 */
export async function createSecret(input: {
  name: string
  kind: Secret['kind']
  provider: string | null
  value: string
}): Promise<Secret> {
  if (!input.value.trim()) throw new Error('a secret needs a value')

  const environments = (await listEnvironments()).filter((e) => e.kind !== 'draft')
  for (const env of environments) {
    if (input.kind === 'credential') {
      await api.post('/v1/credentials', {
        name: input.name,
        provider: input.provider ?? '',
        env: env.slug,
        value: input.value,
      })
    } else {
      await setSecret(input.name, env.slug, input.value)
    }
  }

  const stored = (await listSecrets()).find((s) => s.name === input.name)
  if (!stored) throw new NotFoundError(`secret ${input.name}`)
  return stored
}

/** POST /v1/environments */
export const createEnvironment = (input: {
  name: string
  kind: 'standard' | 'protected'
  description: string
  afterRank: number
}): Promise<EnvironmentDef> =>
  checked(
    'POST /v1/environments',
    environmentDefSchema as unknown as z.ZodType<EnvironmentDef>,
    api.post('/v1/environments', {
      name: input.name.trim(),
      kind: input.kind,
      description: input.description.trim(),
      afterRank: input.afterRank,
    }),
  )

/** POST /v1/workflows */
export async function createWorkflow(input: {
  name: string
  description: string
  trigger: TriggerKind
  projectId: string | null
  /** A template's graph. Omitted means "just the trigger". */
  definition?: WorkflowDefinition
}): Promise<Workflow> {
  const slug = slugify(input.name)
  /* The container and its first draft in one call: a workflow whose creation
     succeeded and whose canvas did not would leave somebody looking at an
     editor with nothing in it and no way to tell why. */
  return checked(
    'POST /v1/workflows',
    workflowSchema as unknown as z.ZodType<Workflow>,
    api.post('/v1/workflows', {
      name: input.name.trim(),
      description: input.description.trim(),
      trigger: input.trigger,
      project: input.projectId
        ? ((await listProjects()).find((p) => p.id === input.projectId)?.slug ?? null)
        : null,
      draft: input.definition
        ? { ...input.definition, name: slug }
        : fx.blankDefinition(slug, input.trigger),
    }),
  )
}

/** Lowercase, hyphens, no leading or trailing punctuation. */
function slugify(value: string): string {
  const slug = value
    .normalize('NFKD')
    .replace(/[̀-ͯ]/g, '')
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '')
  if (!slug) throw new Error('a name needs at least one letter or digit')
  return slug
}
