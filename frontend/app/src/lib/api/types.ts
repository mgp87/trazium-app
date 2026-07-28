/* Shapes mirror the planned /v1 responses (see docs/architecture.md).
   The fixture layer produces these; the real client will too. Nothing in the
   UI should reach past these types. */

export type Uuid = string;
/** Truncated for display: "b41f…9d2a". Full digests never reach the UI. */
export type Hash = string;
export type Iso = string;

/* An environment is whatever the customer named it. Seven is as valid as three,
   so this is a slug rather than a closed union — the ordered list of what
   exists lives in EnvironmentDef, configured per organisation. */
export type Environment = string;

export interface EnvironmentDef {
  slug: Environment;
  name: string;
  /** Promotion order. Lower promotes into higher; draft is always 0. */
  rank: number;
  /**
   * `draft` is the working copy in the editor — it holds no ref and is never
   * promoted into. `protected` environments require a confirmation step.
   */
  kind: 'draft' | 'standard' | 'protected';
  description: string;
}

/** What one environment currently points at, for one workflow. */
export interface WorkflowRef {
  env: Environment;
  /** Null when nothing has ever been promoted here. */
  hash: Hash | null;
  previousHash: Hash | null;
  updatedBy: string | null;
  updatedAt: Iso | null;
  /** How many promotions this environment is behind the newest definition. */
  behind: number;
}

export type RunState =
  | 'pending'
  | 'running'
  | 'waiting_approval'
  | 'completed'
  | 'failed'
  | 'cancelled';

export type TriggerKind = 'webhook' | 'cron' | 'manual';

export interface Org {
  id: Uuid;
  name: string;
  slug: string;
  plan: string;
}

export type Role = 'owner' | 'admin' | 'developer' | 'auditor';

export interface Member {
  id: Uuid;
  name: string;
  email: string;
  role: Role;
  lastActive: Iso;
  status: 'active' | 'invited';
}

export type TokenScope = 'read' | 'write' | 'deploy' | 'admin';

export interface ApiToken {
  id: Uuid;
  name: string;
  prefix: string;
  scopes: TokenScope[];
  createdBy: string;
  createdAt: Iso;
  lastUsedAt: Iso | null;
  expiresAt: Iso | null;
}

export interface Definition {
  hash: Hash;
  kind: 'workflow' | 'policy';
  name: string;
  createdBy: string;
  createdAt: Iso;
  /** Environments whose ref currently points at this hash. */
  refs: Environment[];
  nodeCount: number;
}

export interface Ref {
  name: Environment;
  workflow: string;
  hash: Hash;
  previousHash: Hash | null;
  updatedBy: string;
  updatedAt: Iso;
}

export interface Workflow {
  slug: string;
  name: string;
  description: string;
  trigger: TriggerKind;
  refs: Partial<Record<Environment, Hash>>;
  /** Rolling counts over the retention window, for the list view. */
  runs24h: number;
  failures24h: number;
  lastRunAt: Iso | null;
  updatedBy: string;
  updatedAt: Iso;
}

export interface Run {
  id: Uuid;
  workflow: string;
  workflowName: string;
  env: Environment;
  defHash: Hash;
  state: RunState;
  trigger: TriggerKind;
  startedAt: Iso;
  endedAt: Iso | null;
  durationMs: number | null;
  steps: number;
  /** Null until verify has been run against this run. */
  chainOk: boolean | null;
  /** Set when chainOk is false. */
  divergesAt: number | null;
  costUsd: number;
  tokens: number;
}

export type EventType =
  | 'run.started'
  | 'run.completed'
  | 'run.failed'
  | 'run.cancelled'
  | 'node.started'
  | 'node.completed'
  | 'http.request'
  | 'http.response'
  | 'llm.request'
  | 'llm.response'
  | 'agent.decision'
  | 'approval.requested'
  | 'approval.granted'
  | 'approval.denied'
  | 'ref.updated'
  | 'secret.resolved';

export interface RunEvent {
  seq: number;
  runId: Uuid;
  type: EventType;
  actor: string;
  node: string | null;
  payloadHash: Hash;
  prevHash: Hash;
  eventHash: Hash;
  createdAt: Iso;
  /** Recomputed value when this row diverges — the tamper evidence. */
  recomputedHash?: Hash;
  /** Rendered lazily in the timeline; large payloads live in object storage. */
  payload?: Record<string, unknown>;
  payloadBytes: number;
}

export interface VerifyCheck {
  name:
    | 'chain.walk'
    | 'definition.resolve'
    | 'oversight.attest'
    | 'secrets.redact'
    | 'export.manifest';
  verdict: 'pass' | 'fail';
  detail: string;
}

export interface VerifyResult {
  runId: Uuid;
  checks: VerifyCheck[];
  exitCode: 0 | 1;
  chainHead: Hash;
  ranAt: Iso;
}

export interface Approval {
  runId: Uuid;
  seq: number;
  workflow: string;
  workflowName: string;
  env: Environment;
  node: string;
  question: string;
  requestedAt: Iso;
  waitingMs: number;
  /** Payload summary shown in the inbox without opening the run. */
  summary: string;
}

export interface Secret {
  name: string;
  kind: 'secret' | 'credential';
  /** Present only for credentials. */
  provider?: 'anthropic' | 'openai' | 'azure-openai' | 'slack' | 'google';
  updatedBy: string;
  updatedAt: Iso;
  lastUsedAt: Iso | null;
  /** Workflows whose definitions reference this name. */
  referencedBy: string[];
}

export interface TenantLimits {
  concurrency: { used: number; limit: number };
  runsThisMonth: { used: number; limit: number };
  retentionDays: number;
  maxRunMinutes: number;
  maxStepPayloadMb: number;
  maxSteps: number;
}

export interface OverviewStats {
  runs24h: number;
  failures24h: number;
  awaitingApproval: number;
  /** Runs whose chain has been verified against the retention window. */
  verified: number;
  divergences: number;
  spendUsd30d: number;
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
  | 'approval';

export type NodeFamily =
  | 'trigger'
  | 'logic'
  | 'code'
  | 'connection'
  | 'integration'
  | 'validate'
  | 'model'
  | 'oversight';

/** How the inspector renders a config key. The definition stays plain data. */
export type FieldType =
  | 'text'
  | 'textarea'
  | 'code'
  | 'number'
  | 'select'
  | 'boolean'
  | 'secret'
  | 'list';

export interface FieldSpec {
  key: string;
  type: FieldType;
  label: string;
  placeholder?: string;
  help?: string;
  options?: string[];
  /** For code fields: which language the editor should announce. */
  languageKey?: string;
}

export interface DefNode {
  id: string;
  kind: NodeKind;
  /** Canvas position. Part of the definition, so moving a node changes the hash. */
  x: number;
  y: number;
  config: Record<string, unknown>;
}

export interface DefEdge {
  id: string;
  source: string;
  target: string;
  /** Branch nodes emit labelled edges. */
  label?: string;
}

export interface WorkflowDefinition {
  version: 1;
  name: string;
  nodes: DefNode[];
  edges: DefEdge[];
}
