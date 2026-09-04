/* Shapes mirror the planned /v1 responses (see docs/architecture.md).
   The fixture layer produces these; the real client will too. Nothing in the
   UI should reach past these types. */

export type Uuid = string
/** Truncated for display: "b41f…9d2a". Full digests never reach the UI. */
export type Hash = string
export type Iso = string

/* An environment is whatever the customer named it. Seven is as valid as three,
   so this is a slug rather than a closed union — the ordered list of what
   exists lives in EnvironmentDef, configured per organisation. */
export type Environment = string

export interface EnvironmentDef {
  slug: Environment
  name: string
  /** Promotion order, as configured. Lower promotes into higher. */
  rank: number
  /**
   * `draft` is the working copy in the editor — it holds no ref and is never
   * promoted into. `protected` environments require a confirmation step.
   */
  kind: 'draft' | 'standard' | 'protected'
  /**
   * `draft` and `prod` must exist and cannot be deleted, because a workflow has
   * to start somewhere and end somewhere. Nothing forces you to use them: a
   * definition can sit in draft forever.
   */
  mandatory: boolean
  description: string
}

/** What one environment currently points at, for one workflow. */
export interface WorkflowRef {
  env: Environment
  /** Null when nothing has ever been promoted here. */
  hash: Hash | null
  previousHash: Hash | null
  updatedBy: string | null
  updatedAt: Iso | null
  /**
   * How many promotions this environment is behind the newest definition.
   * Derived here, not served: the API returns the pointer, and the version
   * list next to it is what makes "behind" a number. Optional because a caller
   * that has not loaded the versions cannot honestly claim one.
   */
  behind?: number
}

export type RunState =
  | 'pending'
  | 'running'
  | 'waiting_approval'
  | 'paused'
  | 'completed'
  | 'failed'
  | 'cancelled'

export type TriggerKind = 'webhook' | 'cron' | 'manual'

export interface Org {
  id: Uuid
  name: string
  slug: string
  plan: string
}

export type Role = 'owner' | 'admin' | 'developer' | 'auditor'

export interface Member {
  id: Uuid
  name: string
  email: string
  role: Role
  /** Null until they have signed in once. */
  lastActive: Iso | null
  status: 'active' | 'invited'
  joinedAt: Iso
}

export type TokenScope = 'read' | 'write' | 'deploy' | 'admin' | 'ingest'

export interface ApiToken {
  id: Uuid
  name: string
  prefix: string
  scopes: TokenScope[]
  createdBy: string
  createdAt: Iso
  lastUsedAt: Iso | null
  expiresAt: Iso | null
}

export interface Definition {
  hash: Hash
  kind: 'workflow' | 'policy'
  name: string
  createdBy: string
  createdAt: Iso
  /** Environments whose ref currently points at this hash. */
  refs: Environment[]
  nodeCount: number
}

export interface Ref {
  name: Environment
  workflow: string
  hash: Hash
  previousHash: Hash | null
  updatedBy: string
  updatedAt: Iso
}

export interface Workflow {
  slug: string
  name: string
  description: string
  trigger: TriggerKind
  /**
   * How many times the working copy has been saved. Not the definition's
   * schema version and not a content hash — it is a human counter, so an
   * operator can say "revision 12" out loud and mean something.
   */
  revision: number
  refs: Partial<Record<Environment, Hash>>
  /** Rolling counts over the retention window, for the list view. */
  runs24h: number
  failures24h: number
  lastRunAt: Iso | null
  updatedBy: string
  updatedAt: Iso
}

export interface Run {
  id: Uuid
  workflow: string
  workflowName: string
  env: Environment
  defHash: Hash
  state: RunState
  trigger: TriggerKind
  startedAt: Iso
  endedAt: Iso | null
  durationMs: number | null
  steps: number
  /** Null until verify has been run against this run. */
  chainOk: boolean | null
  /** Set when chainOk is false. */
  divergesAt: number | null
  costUsd: number
  tokens: number
  /** The run this one replayed, if it is a replay. */
  parentRunId: Uuid | null
  /** The parent seq it resumed from: steps the parent completed before this
      were carried over, and this step onward ran again. */
  resumedFrom: number | null
  policyHash?: string | null
}

/* Exactly what the engine writes, under the engine's names. A type the backend
   never emits is a screen written against a fiction — which is how a timeline
   comes to draw every finished step as still running. */
export type EventType =
  | 'run.started'
  | 'run.completed'
  | 'run.failed'
  | 'run.cancelled'
  | 'run.cancel_requested'
  | 'step.started'
  | 'step.completed'
  | 'step.failed'
  | 'llm.called'
  | 'agent.decision'
  | 'agent.iteration'
  | 'agent.context_compacted'
  | 'agent.reflected'
  | 'agent.satisfied'
  | 'harness.violation'
  | 'approval.requested'
  | 'approval.granted'
  | 'approval.denied'
  | 'ref.updated'

export interface RunEvent {
  seq: number
  runId: Uuid
  type: EventType
  actor: string
  node: string | null
  payloadHash: Hash
  prevHash: Hash
  eventHash: Hash
  createdAt: Iso
  /** Recomputed value when this row diverges — the tamper evidence. */
  recomputedHash?: Hash
  /** Rendered lazily in the timeline; large payloads live in object storage. */
  payload?: Record<string, unknown>
  payloadBytes: number
}

export interface VerifyCheck {
  /* The two the API implements today are chain.walk and payload.rehash: the
     first recomputes every event hash, the second rehashes the bytes each event
     points at. They are separate because a blob rewritten in object storage
     leaves the chain intact — the event still hashes correctly, it is the thing
     it names that changed. The rest arrive with the features they belong to. */
  name:
    | 'chain.walk'
    | 'payload.rehash'
    | 'definition.resolve'
    | 'oversight.attest'
    | 'secrets.redact'
    | 'export.manifest'
  verdict: 'pass' | 'fail'
  detail: string
}

export interface VerifyResult {
  runId: Uuid
  checks: VerifyCheck[]
  exitCode: 0 | 1
  chainHead: Hash
  ranAt: Iso
}

export interface Approval {
  runId: Uuid
  seq: number
  workflow: string
  workflowName: string
  env: Environment
  node: string
  question: string
  requestedAt: Iso
  waitingMs: number
  /** Payload summary shown in the inbox without opening the run. */
  summary: string
}

export interface Secret {
  name: string
  kind: 'secret' | 'credential'
  /** Present only for credentials. */
  provider?: string
  updatedBy: string
  updatedAt: Iso
  lastUsedAt: Iso | null
  /** Workflows whose definitions reference this name. */
  referencedBy: string[]
  /**
   * One name, a different value per environment — the same shape as a named
   * credential. A definition referencing this name cannot be promoted into an
   * environment missing from this list.
   */
  setIn: Environment[]
}

export interface TenantLimits {
  concurrency: { used: number; limit: number }
  runsThisMonth: { used: number; limit: number }
  retentionDays: number
  maxRunMinutes: number
  maxStepPayloadMb: number
  maxSteps: number
}

export interface OverviewStats {
  runs24h: number
  failures24h: number
  awaitingApproval: number
  /** Runs whose chain has been verified against the retention window. */
  verified: number
  divergences: number
  /**
   * Model tokens over the trailing thirty days. Not money: nothing in this
   * product knows what a model costs until billing brings a price list with an
   * effective date, and a tile reading `$0.00` over real traffic would be
   * worse than one reading nothing — zero reads as free.
   */
  tokens30d: number
}

/* ------------------------------------------------------------ definitions */

export type NodeKind =
  | 'trigger.webhook'
  | 'trigger.cron'
  | 'trigger.manual'
  | 'trigger.form'
  | 'trigger.inbox'
  | 'logic.branch'
  | 'logic.filter'
  | 'logic.loop'
  | 'logic.merge'
  | 'logic.wait'
  | 'code.custom'
  | 'connection.http'
  | 'connection.sql'
  | 'connection.rag'
  | 'connection.graphrag'
  | 'connection.slack'
  | 'connection.email'
  | 'connection.sheets'
  | 'connection.sftp'
  | 'connection.s3'
  | 'integration.salesforce'
  | 'integration.hubspot'
  | 'integration.stripe'
  | 'integration.github'
  | 'integration.gitlab'
  | 'integration.bitbucket'
  | 'integration.jira'
  | 'integration.linear'
  | 'integration.trello'
  | 'integration.notion'
  | 'integration.zendesk'
  | 'integration.gmail'
  | 'integration.outlook'
  | 'integration.teams'
  | 'integration.telegram'
  | 'integration.whatsapp'
  | 'integration.typeform'
  | 'integration.resend'
  | 'integration.brevo'
  | 'integration.marketing_cloud'
  | 'integration.mailchimp'
  | 'integration.klaviyo'
  | 'integration.braze'
  | 'validate.schema'
  | 'validate.regex'
  | 'validate.pii'
  | 'validate.guard'
  | 'validate.assert'
  | 'oversight.hotl'
  | 'oversight.hic'
  | 'oversight.killswitch'
  | 'oversight.constraint'
  | 'oversight.transparency'
  | 'oversight.risk_log'
  | 'model.llm'
  | 'model.embed'
  | 'model.agent'
  | 'approval'

export type NodeFamily =
  | 'trigger'
  | 'logic'
  | 'code'
  | 'connection'
  | 'integration'
  | 'validate'
  | 'model'
  | 'oversight'

/** How the inspector renders a config key. The definition stays plain data. */
export type FieldType =
  | 'text'
  | 'textarea'
  | 'code'
  | 'number'
  | 'select'
  | 'boolean'
  | 'secret'
  | 'list'
  /**
   * A set of node ids drawn from the graph rather than typed. An agent's tools
   * are the boxes wired to it, so the field offers those and nothing else —
   * a hand-written id is a tool that does not exist until somebody draws it.
   */
  | 'nodes'

export interface FieldSpec {
  key: string
  type: FieldType
  label: string
  placeholder?: string
  help?: string
  options?: string[]
  /** For code fields: which language the editor should announce. */
  languageKey?: string
}

export interface DefNode {
  id: string
  kind: NodeKind
  /* Canvas position, when anybody has said. Part of the definition, so moving
     a node changes the hash — and absent is not (0, 0).

     Somebody writing YAML by hand is describing a workflow, not a drawing;
     asking them for pixel coordinates before their file will run is asking
     them to do the canvas's job. An unplaced node is laid out for display by
     `lib/layout` and stored exactly as it was written, because a definition on
     the server that differs from the file in the repository is the one thing
     this product cannot afford. Use `place()` before reading these. */
  x?: number
  y?: number
  config: Record<string, unknown>
}

export interface DefEdge {
  id: string
  source: string
  target: string
  /** Branch nodes emit labelled edges. */
  label?: string
}

export interface WorkflowDefinition {
  version: 1
  name: string
  nodes: DefNode[]
  edges: DefEdge[]
}

/* ------------------------------------------------------------------ usage

   Usage is served as a rollup, not as raw runs. Thirty days of events is far
   more than a browser should aggregate, and the numbers a finance or platform
   owner reads have to match what the meter charged — so the backend folds and
   the UI renders what it is given. */

export type UsageRange = '24h' | '7d' | '30d'

export interface LogLine extends RunEvent {
  workflow: string
  workflowName: string
  env: Environment
  runState: RunState
}

export interface LogQuery {
  /** Free text over type, node, actor and run id. */
  q?: string
  workflow?: string
  env?: Environment
  type?: EventType
  /** Only events belonging to runs whose chain diverges. */
  divergedOnly?: boolean
  limit?: number
}

/** One bucket: an hour for the 24h range, a day otherwise. */
export interface UsageBucket {
  start: Iso
  runs: number
  failed: number
  approvals: number
  /** Latency percentiles over completed runs in the bucket. */
  p50Ms: number
  p95Ms: number
  tokens: number
}

/** A rollup by workflow, environment or trigger — same shape, one renderer. */
export interface UsageSlice {
  key: string
  label: string
  runs: number
  failed: number
  p95Ms: number
  tokens: number
  /** Fraction of the window's runs, precomputed so the bar and the figure agree. */
  share: number
}

/** What a model was actually asked, from the events that reported it. */
export interface ModelUsage {
  model: string
  provider: string
  calls: number
  tokensIn: number
  tokensOut: number
  /** Mean tokens out per call — the number that moves a forecast most. */
  avgOutPerCall: number
}

/* No money here, deliberately.

   Nothing in this product knows what a model costs. There is no price
   catalogue and there will not be one until billing brings one with an
   effective date, because a price without one silently rewrites last month's
   figures. A spend column reading $0.00 for real traffic would be worse than
   no column at all: zero reads as free. */

export interface UsageReport {
  range: UsageRange
  from: Iso
  to: Iso
  /** 'hour' for 24h, 'day' otherwise. Drives the axis labels. */
  grain: 'hour' | 'day'
  buckets: UsageBucket[]
  totals: {
    runs: number
    failed: number
    approvals: number
    tokensIn: number
    tokensOut: number
    p50Ms: number
    p95Ms: number
    verified: number
    divergences: number
  }
  byWorkflow: UsageSlice[]
  byEnvironment: UsageSlice[]
  byTrigger: UsageSlice[]
  models: ModelUsage[]
  plan: PlanStanding
}

/** Where this month stands against what the plan allows. */
export interface PlanStanding {
  runsUsed: number
  /** Zero means unmetered — a plan somebody negotiated, not a plan of none. */
  runsAllowed: number
  resetsAt: Iso
  retentionDays: number
  concurrency: number
  /** The oldest run still held. A retention promise means little without it. */
  oldestRun: Iso | null
}

/* ----------------------------------------------------------- execution path

   The path is not a second source of truth. Every step below is folded from
   the same events the log shows, which is why a step carries the seq range and
   the chain hash it ends on: you can take either number to the ledger and land
   on the row it came from. */

export interface PathStep {
  node: string
  /** Sequence numbers of the events this step folds, in order. */
  seqs: number[]
  firstSeq: number
  lastSeq: number
  startedAt: Iso
  endedAt: Iso | null
  durationMs: number | null
  /** The chain hash at the step's last event. */
  eventHash: Hash
  state: 'ok' | 'running' | 'waiting' | 'failed' | 'diverged'
  /** Present when the step ran a model call. */
  tokens?: number
}

/* ------------------------------------------------------------- run trace

   The trace paints run state onto the definition's graph. The two are kept
   apart on purpose: layout comes from the definition — the thing that was
   signed and promoted — and state is a separate array keyed by node id. A
   trace can therefore never invent a node that was not in the definition, and
   a run against an older definition draws that older shape. */

export type StepPhase =
  | 'pending'
  | 'running'
  | 'completed'
  | 'failed'
  | 'skipped'
  | 'waiting_approval'
  | 'diverged'

export interface StepState {
  node: string
  phase: StepPhase
  startedAt: Iso | null
  endedAt: Iso | null
  durationMs: number | null
  /** Sequence numbers in the chain this step covers. Empty when never reached. */
  seqs: number[]
  /** Chain hash at the step's last event, or null if it never ran. */
  eventHash: Hash | null
  tokens?: number
}

/** What the inspector shows for one step. Fetched on demand, never preloaded. */
export interface StepDetail {
  node: string
  input: Record<string, unknown> | null
  output: Record<string, unknown> | null
  events: RunEvent[]
}

/* ------------------------------------------------------------- projects

   A project is the unit of ownership: workflows belong to one, people are
   granted a role in one. Org-level roles still apply — a project grant can
   narrow what somebody sees, never widen it past what the org role allows. */

export interface Project {
  id: Uuid
  /**
   * The project's URL identity — /projects/hiring/runs. Derived from the name
   * at creation and stable from then on: a slug that renamed with the project
   * would break every link an auditor ever filed, which is the drift the
   * earlier no-slug position guarded against. The name stays free to change;
   * the slug does not.
   */
  slug: string
  name: string
  description: string
  /**
   * What the project is about, in the organisation's own words — "Finance",
   * "Customer support". Free text rather than a closed list: every company
   * groups its work differently, and a fixed enum would be wrong for most.
   */
  tag: string
  /**
   * Member ids with the role they hold *in this project*, plus an optional
   * title. The role decides what they may do; the title decides nothing at all
   * — it is how the organisation describes the person ("Tech lead",
   * "Architect"), which is information a permission model has no place
   * encoding but a reader still needs.
   */
  members: { memberId: Uuid; role: Role; title?: string }[]
  /** Who answers for this project. Always one of `members`. */
  ownerId: Uuid | null
  /** Workflow slugs filed under this project. */
  workflows: string[]
  createdBy: string
  createdAt: Iso
  updatedBy: string
  updatedAt: Iso
}

/* -------------------------------------------------------------- alerts

   An alert is a standing question about the ledger — "did anything diverge",
   "is the spend past the line" — evaluated on a window and delivered to a
   channel. Firings are recorded so the answer is auditable after the fact. */

/**
 * What a rule asks about.
 *
 * `failure_rate` is a percentage of the window's runs rather than a count —
 * three failures mean something different on a Tuesday morning than at four on
 * a Sunday. `queue_depth` and `approvals_waiting` are about now rather than
 * about the window; the window still throttles how often they are said.
 *
 * There is no metric for money. Nothing in this product knows what a model
 * costs until billing brings a price list with an effective date, and a rule
 * about spend would be one that never fires — a silence indistinguishable from
 * everything being fine.
 */
export type AlertMetric =
  | 'failure_rate'
  | 'divergences'
  | 'run_duration_p95'
  | 'queue_depth'
  | 'approvals_waiting'

export type AlertChannel = 'email' | 'slack' | 'webhook'

export interface AlertRule {
  id: Uuid
  name: string
  metric: AlertMetric
  /** Fires when the metric over `windowMinutes` goes above this. */
  threshold: number
  /**
   * The window, and also the throttle: a metric over fifteen minutes stays
   * over the line for fifteen minutes, so a rule that fired waits a window
   * before firing again.
   */
  windowMinutes: number
  /** Empty means every workflow. */
  workflows: string[]
  /** Empty means every environment. */
  environments: Environment[]
  channel: AlertChannel
  target: string
  enabled: boolean
  createdBy: string
  createdAt: Iso
  lastFiredAt: Iso | null
  firedCount: number
}

export interface AlertEvent {
  id: Uuid
  ruleId: Uuid
  ruleName: string
  severity: 'critical' | 'warning' | 'info'
  message: string
  observed: number
  threshold: number
  runId: Uuid | null
  firedAt: Iso
  acknowledgedBy: string | null
}

/* ------------------------------------------------------------ schedules */

export interface Schedule {
  id: Uuid
  workflow: string
  workflowName: string
  env: Environment
  /** Standard five-field cron. The schedule is versioned inside the definition. */
  cron: string
  timezone: string
  enabled: boolean
  lastRunAt: Iso | null
  nextRunAt: Iso
  createdBy: string
}

/* ---------------------------------------------------------- permissions

   The matrix the admin screen renders. Roles are fixed; what each one may do
   is data, so the screen never hardcodes a grid. */

export type Capability =
  | 'workflow.read'
  | 'workflow.write'
  | 'definition.push'
  | 'env.promote'
  | 'env.promote_protected'
  | 'secret.write'
  | 'run.cancel'
  | 'approval.decide'
  | 'member.manage'
  | 'token.manage'
  | 'project.manage'

/**
 * One thing a person might do, and who may do it.
 *
 * Derived on the server from the function that decides it, rather than stored
 * beside it, so the rules a screen shows cannot drift from the rules the API
 * applies. That also makes it read-only: there is nothing to write to. Roles
 * become configurable with RBAC; until then a checkbox somebody could tick
 * would change nothing, which is worse than a row somebody can read.
 */
export interface CapabilityRule {
  capability: Capability
  /** The scope the API asks for, so a row can be matched against a token's. */
  scope: TokenScope
  roles: Role[]
  /** An API key cannot do this however it was scoped — it belongs to a person. */
  peopleOnly: boolean
  /** An owner's alone, whatever the scope says. */
  ownerOnly: boolean
}

/* ---------------------------------------------------------------- viewer

   Who is looking. Distinct from Member because the viewer knows things about
   itself a directory row does not carry — which projects it can reach, when it
   joined, which organisation it is currently acting in. */

export interface Viewer {
  /** Our id for this person — the one every event in the log names. */
  id: Uuid
  name: string
  email: string
  role: Role
  orgId: Uuid
  orgName: string
  /** From WorkOS, where a person changes it. Null renders the monogram. */
  avatarUrl: string | null
  /** The browser's, because nothing stores a preference for it. */
  timezone: string
  locale: string
  joinedAt: Iso
}

/* ------------------------------------------------------- human-in-command */

export interface KillSwitch {
  id: string
  scope: 'org' | 'env' | 'workflow'
  target: string | null
  engagedAt: Iso
  engagedBy: string
  reason: string
  disarmAskedAt: Iso | null
  disarmAskedBy: string | null
  disarmedAt: Iso | null
  disarmedBy: string | null
  disarmReason: string | null
  /** How many runs it caught when it was engaged. */
  stopped: number
}

/** What the second step of a release has to echo, and what it is about to let go. */
export interface DisarmChallenge {
  token: string
  scope: string
  target: string | null
  reason: string
  engagedBy: string
  engagedAt: Iso
}

export interface Boundary {
  id: string
  nodeKind: string
  matches: string | null
  reason: string
  createdAt: Iso
  createdBy: string
}

export interface Cassette {
  id: string
  workflowSlug: string
  name: string
  sourceRun: string
  defHash: string
  bodyHash: string
  /** How many node outputs it recorded. */
  entries: number
  createdBy: string
  createdAt: Iso
}

export interface PolicyRef {
  workflowSlug: string
  envSlug: string
  policyHash: string
  name: string | null
  previousHash: string | null
  updatedBy: string
  updatedAt: Iso
}

export interface PolicyViolation {
  runId: string
  node: string | null
  rule: string
  detail: string
  at: Iso
}
