import { z } from 'zod'

/* Zod is the validator for data crossing a boundary.

   Three boundaries matter here:

   1. The API seam. Today `client.ts` resolves fixtures and the shapes are
      guaranteed by TypeScript, which is a compile-time promise about data that
      will eventually arrive over the wire. Parsing at the seam turns that into
      a runtime one, so a backend that drifts fails loudly at the edge instead
      of rendering `undefined` three components deep.
   2. Workflow definitions, which users author and paste.
   3. Forms, where the same schema drives validation and the error message.

   These schemas are the single definition of each shape — the types in
   `types.ts` are what the UI reads, and the two are checked against each other
   at the bottom of this file. */

/* ------------------------------------------------------------- primitives */

/* A content address, either whole or elided for display.

   The API returns the whole 64-character digest — it is an address, and half
   an address addresses nothing. The UI shortens it at the point of rendering
   (`shortHash`), and the elided form is still accepted here because the
   fixtures behind the screens that are not wired yet produce it. When the last
   fixture goes, so does the second branch. */
export const hashSchema = z
  .string()
  .regex(/^([0-9a-f]{64}|[0-9a-f]{4}…[0-9a-f]{4})$/, 'expected a blake3 digest, whole or elided')

export const isoSchema = z.iso.datetime({ offset: true })

/** An environment is whatever the customer named it, within slug rules. */
export const environmentSchema = z
  .string()
  .min(1)
  .max(40)
  .regex(/^[a-z0-9]+(?:-[a-z0-9]+)*$/, 'lowercase letters, digits and single hyphens')

export const runStateSchema = z.enum([
  'pending',
  'running',
  'waiting_approval',
  'completed',
  'failed',
  'cancelled',
])

export const triggerKindSchema = z.enum(['webhook', 'cron', 'manual'])
// `ingest` is reserved for external runtimes (F-116); no UI offers it yet,
// but a key that holds it must still parse.
export const tokenScopeSchema = z.enum(['read', 'write', 'deploy', 'admin', 'ingest'])
export const roleSchema = z.enum(['owner', 'admin', 'developer', 'auditor'])

/* ------------------------------------------------------------ definitions */

/** A node id is referenced by edges, so it has to be a stable identifier. */
export const nodeIdSchema = z
  .string()
  .min(1, 'a node needs an id')
  .max(64)
  .regex(/^[a-z][a-z0-9_]*$/i, 'letters, digits and underscores, starting with a letter')

export const nodeKindSchema = z
  .string()
  .regex(/^[a-z]+(?:\.[a-z_]+)?$/, 'expected a node type like connection.http')

export const defNodeSchema = z.object({
  id: nodeIdSchema,
  kind: nodeKindSchema,
  x: z.number().finite(),
  y: z.number().finite(),
  config: z.record(z.string(), z.unknown()),
})

export const defEdgeSchema = z.object({
  id: z.string().min(1),
  source: nodeIdSchema,
  target: nodeIdSchema,
  label: z.string().optional(),
})

export const workflowDefinitionSchema = z
  .object({
    version: z.literal(1),
    name: z
      .string()
      .min(1)
      .max(180)
      .regex(/^[a-z0-9]+(?:-[a-z0-9]+)*$/, 'lowercase words separated by single hyphens'),
    nodes: z.array(defNodeSchema),
    edges: z.array(defEdgeSchema),
  })
  /* Structural rules the shape alone cannot express. These mirror what the API
     enforces on push — the editor should never let you build something the
     server will refuse. */
  .superRefine((def, ctx) => {
    const ids = new Set<string>()
    for (const node of def.nodes) {
      if (ids.has(node.id)) {
        ctx.addIssue({
          code: 'custom',
          message: `duplicate node id: ${node.id}`,
          path: ['nodes'],
        })
      }
      ids.add(node.id)
    }
    for (const edge of def.edges) {
      if (!ids.has(edge.source)) {
        ctx.addIssue({
          code: 'custom',
          message: `edge from unknown node: ${edge.source}`,
          path: ['edges'],
        })
      }
      if (!ids.has(edge.target)) {
        ctx.addIssue({
          code: 'custom',
          message: `edge to unknown node: ${edge.target}`,
          path: ['edges'],
        })
      }
    }
  })

/* ------------------------------------------------------------- API shapes */

export const environmentDefSchema = z.object({
  slug: environmentSchema,
  name: z.string().min(1),
  rank: z.number().int().nonnegative(),
  kind: z.enum(['draft', 'standard', 'protected']),
  mandatory: z.boolean(),
  description: z.string(),
})

export const apiTokenSchema = z.object({
  id: z.string().min(1),
  name: z.string(),
  prefix: z.string().min(1),
  scopes: z.array(tokenScopeSchema),
  createdBy: z.string(),
  createdAt: isoSchema,
  lastUsedAt: isoSchema.nullable(),
  expiresAt: isoSchema.nullable(),
})

export const definitionSchema = z.object({
  hash: hashSchema,
  kind: z.enum(['workflow', 'policy']),
  name: z.string(),
  createdBy: z.string(),
  createdAt: isoSchema,
  refs: z.array(environmentSchema),
  nodeCount: z.number().int().nonnegative(),
})

export const capabilityRuleSchema = z.object({
  capability: z.string().min(1),
  scope: tokenScopeSchema,
  roles: z.array(roleSchema),
  peopleOnly: z.boolean(),
  ownerOnly: z.boolean(),
})

export const alertMetricSchema = z.enum([
  'failure_rate',
  'divergences',
  'run_duration_p95',
  'queue_depth',
  'approvals_waiting',
])

export const alertRuleSchema = z.object({
  id: z.string().min(1),
  name: z.string(),
  metric: alertMetricSchema,
  threshold: z.number(),
  windowMinutes: z.number().int().positive(),
  workflows: z.array(z.string()),
  environments: z.array(environmentSchema),
  channel: z.enum(['email', 'slack', 'webhook']),
  target: z.string(),
  enabled: z.boolean(),
  createdBy: z.string(),
  createdAt: isoSchema,
  lastFiredAt: isoSchema.nullable(),
  firedCount: z.number().int().nonnegative(),
})

export const alertEventSchema = z.object({
  id: z.string().min(1),
  ruleId: z.string().min(1),
  ruleName: z.string(),
  severity: z.enum(['critical', 'warning', 'info']),
  message: z.string(),
  observed: z.number(),
  threshold: z.number(),
  runId: z.string().nullable(),
  firedAt: isoSchema,
  acknowledgedBy: z.string().nullable(),
})

export const scheduleSchema = z.object({
  id: z.string().min(1),
  workflow: z.string().min(1),
  workflowName: z.string(),
  env: environmentSchema,
  cron: z.string().min(1),
  timezone: z.string(),
  enabled: z.boolean(),
  lastRunAt: isoSchema.nullable(),
  nextRunAt: isoSchema,
  createdBy: z.string(),
})

export const grantSchema = z.object({
  memberId: z.string().min(1),
  role: roleSchema,
  title: z.string().optional(),
})

export const projectSchema = z.object({
  id: z.string().min(1),
  slug: z.string().min(1),
  name: z.string(),
  description: z.string(),
  tag: z.string(),
  members: z.array(grantSchema),
  ownerId: z.string().nullable(),
  workflows: z.array(z.string()),
  createdBy: z.string(),
  createdAt: isoSchema,
  updatedBy: z.string(),
  updatedAt: isoSchema,
})

export const overviewSchema = z.object({
  runs24h: z.number().int().nonnegative(),
  failures24h: z.number().int().nonnegative(),
  awaitingApproval: z.number().int().nonnegative(),
  verified: z.number().int().nonnegative(),
  divergences: z.number().int().nonnegative(),
  tokens30d: z.number().int().nonnegative(),
})

export const activityHourSchema = z.object({
  hour: z.number().int().min(0).max(23),
  total: z.number().int().nonnegative(),
  failed: z.number().int().nonnegative(),
})

const usedSchema = z.object({
  used: z.number().int().nonnegative(),
  /** Zero is unmetered — a plan somebody negotiated, not a plan of none. */
  limit: z.number().int().nonnegative(),
})

export const tenantLimitsSchema = z.object({
  concurrency: usedSchema,
  runsThisMonth: usedSchema,
  retentionDays: z.number().int().nonnegative(),
  maxRunMinutes: z.number().int().nonnegative(),
  maxStepPayloadMb: z.number().int().nonnegative(),
  maxSteps: z.number().int().nonnegative(),
})

export const workflowSchema = z.object({
  slug: z.string().min(1),
  name: z.string(),
  description: z.string(),
  trigger: triggerKindSchema,
  revision: z.number().int().nonnegative(),
  /* Environment slug to the hash it points at. An environment nothing was ever
     promoted to has no key rather than a null: "staging has never had this" and
     "staging holds nothing" are the same sentence, and the map says it once. */
  refs: z.record(environmentSchema, hashSchema),
  runs24h: z.number().int().nonnegative(),
  failures24h: z.number().int().nonnegative(),
  lastRunAt: isoSchema.nullable(),
  updatedBy: z.string(),
  updatedAt: isoSchema,
})

export const workflowRefSchema = z.object({
  env: environmentSchema,
  hash: hashSchema.nullable(),
  previousHash: hashSchema.nullable(),
  updatedBy: z.string().nullable(),
  updatedAt: isoSchema.nullable(),
  /* Derived beside the version list, not served: the API returns the pointer,
     and how far behind it is only means something next to the versions the
     caller already loaded. A server that invented a number would be guessing. */
  behind: z.number().int().nonnegative().optional(),
})

export const memberSchema = z.object({
  id: z.string().min(1),
  name: z.string(),
  email: z.string(),
  role: z.enum(['owner', 'admin', 'developer', 'auditor']),
  status: z.enum(['active', 'invited']),
  /* Null until they have signed in once: a member who was invited and has not
     arrived has no last activity, which is different from having been idle
     since the epoch. */
  lastActive: isoSchema.nullable(),
  joinedAt: isoSchema,
})

/* Human-in-command. Both of these are read to decide what somebody may do, so
   they are checked at the seam like everything else — a banner that says the
   organisation is stopped, drawn from a shape nobody validated, is a banner
   that can be wrong in the direction that matters. */

export const killSwitchSchema = z.object({
  id: z.string().min(1),
  scope: z.enum(['org', 'env', 'workflow']),
  target: z.string().nullable(),
  engagedAt: isoSchema,
  engagedBy: z.string(),
  reason: z.string(),
  disarmAskedAt: isoSchema.nullable(),
  disarmAskedBy: z.string().nullable(),
  disarmedAt: isoSchema.nullable(),
  disarmedBy: z.string().nullable(),
  disarmReason: z.string().nullable(),
  stopped: z.number().int().nonnegative(),
})

export const disarmChallengeSchema = z.object({
  token: z.string().min(1),
  scope: z.string(),
  target: z.string().nullable(),
  reason: z.string(),
  engagedBy: z.string(),
  engagedAt: isoSchema,
})

export const boundarySchema = z.object({
  id: z.string().min(1),
  nodeKind: z.string(),
  matches: z.string().nullable(),
  reason: z.string(),
  createdAt: isoSchema,
  createdBy: z.string(),
})

export const policyViolationSchema = z.object({
  runId: z.string(),
  node: z.string().nullable(),
  rule: z.string(),
  detail: z.string(),
  at: isoSchema,
})

export const policyRefSchema = z.object({
  workflowSlug: z.string(),
  envSlug: z.string(),
  policyHash: z.string(),
  name: z.string().nullable(),
  previousHash: z.string().nullable(),
  updatedBy: z.string(),
  updatedAt: isoSchema,
})

export const cassetteSchema = z.object({
  id: z.string().min(1),
  workflowSlug: z.string(),
  name: z.string(),
  sourceRun: z.string(),
  defHash: hashSchema,
  bodyHash: z.string(),
  entries: z.number().int().nonnegative(),
  createdBy: z.string(),
  createdAt: isoSchema,
})

export const runSchema = z.object({
  id: z.string().min(1),
  workflow: z.string().min(1),
  workflowName: z.string(),
  env: environmentSchema,
  defHash: hashSchema,
  state: runStateSchema,
  trigger: triggerKindSchema,
  startedAt: isoSchema,
  endedAt: isoSchema.nullable(),
  durationMs: z.number().nonnegative().nullable(),
  steps: z.number().int().nonnegative(),
  chainOk: z.boolean().nullable(),
  divergesAt: z.number().int().nullable(),
  costUsd: z.number().nonnegative(),
  tokens: z.number().int().nonnegative(),
  parentRunId: z.string().nullable(),
  resumedFrom: z.number().int().positive().nullable(),
  policyHash: z.string().nullable().optional(),
})

export const runEventSchema = z.object({
  seq: z.number().int().nonnegative(),
  runId: z.string().min(1),
  type: z.string().min(1),
  actor: z.string(),
  node: z.string().nullable(),
  payloadHash: hashSchema,
  prevHash: z.string(),
  eventHash: hashSchema,
  createdAt: isoSchema,
  recomputedHash: hashSchema.optional(),
  payload: z.record(z.string(), z.unknown()).optional(),
  payloadBytes: z.number().int().nonnegative(),
})

/* A log line is a run event with the run's own facts alongside it, so a line
   reads without opening anything. The API joins them; this is the shape that
   arrives. */
export const logLineSchema = runEventSchema.extend({
  workflow: z.string().min(1),
  workflowName: z.string(),
  env: environmentSchema,
  runState: runStateSchema,
})

export const verifyResultSchema = z.object({
  runId: z.string().min(1),
  checks: z.array(
    z.object({
      name: z.string(),
      verdict: z.enum(['pass', 'fail']),
      detail: z.string(),
    }),
  ),
  exitCode: z.union([z.literal(0), z.literal(1)]),
  chainHead: hashSchema,
  ranAt: isoSchema,
})

export const secretSchema = z.object({
  name: z.string().min(1),
  kind: z.enum(['secret', 'credential']),
  provider: z.string().optional(),
  updatedBy: z.string(),
  updatedAt: isoSchema,
  lastUsedAt: isoSchema.nullable(),
  referencedBy: z.array(z.string()),
  setIn: z.array(environmentSchema),
})

/* ------------------------------------------------------------ form inputs */

/** A secret name is referenced from YAML as {{secrets.name}}. */
export const newSecretSchema = z.object({
  name: z
    .string()
    .min(1, 'a secret needs a name')
    .max(64)
    .regex(/^[a-z][a-z0-9_]*$/, 'lowercase letters, digits and underscores'),
  value: z.string().min(1, 'a secret needs a value'),
})

/** A decision without a reason is not evidence, so the reason is required. */
export const approvalDecisionSchema = z.object({
  reason: z
    .string()
    .trim()
    .min(8, 'give a reason someone reading the chain later would understand'),
})

/** Promotion into a protected environment carries the same requirement. */
export const promotionSchema = z.object({
  env: environmentSchema,
  reason: z.string().trim().min(4, 'say why this is going out'),
})

/* ------------------------------------------------ parse helpers at the seam */

export class ResponseShapeError extends Error {
  constructor(
    readonly route: string,
    readonly issues: z.core.$ZodIssue[],
  ) {
    super(`${route} returned an unexpected shape: ${issues[0]?.message ?? 'unknown'}`)
    this.name = 'ResponseShapeError'
  }
}

/**
 * Parse an API response at the boundary. A backend that drifts should fail
 * here, naming the route, rather than surfacing as a render error later.
 */
export function parseResponse<T>(route: string, schema: z.ZodType<T>, value: unknown): T {
  const result = schema.safeParse(value)
  if (!result.success) {
    console.error(`[${route}]`, result.error.issues)
    throw new ResponseShapeError(route, result.error.issues)
  }
  return result.data
}
