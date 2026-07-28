/* The seam.

   Every screen reads through this module and nothing else. Today it resolves
   fixtures; when crates/api exists, each function becomes a fetch against the
   same /v1 route named in its comment and the rest of the app does not move.

   The UI calls the same endpoints the CLI does — there is no privileged
   internal route, so nothing may be added here that /v1 would not expose. */

import { z } from 'zod';
import * as fx from './fixtures';
import {
  environmentDefSchema,
  parseResponse,
  runEventSchema,
  runSchema,
  secretSchema,
  verifyResultSchema,
  workflowRefSchema,
} from '../schema';
import type {
  ApiToken,
  EnvironmentDef,
  WorkflowRef,
  Approval,
  Definition,
  Member,
  Org,
  OverviewStats,
  Run,
  RunEvent,
  Secret,
  TenantLimits,
  VerifyResult,
  Workflow,
  LogLine,
  LogQuery,
  UsageRange,
  UsageReport,
  StepDetail,
  WorkflowDefinition,
} from './types';

/** Stand-in for network latency so loading states are real during development. */
const LATENCY_MS = 0;

async function resolve<T>(value: T): Promise<T> {
  if (LATENCY_MS > 0) await new Promise((r) => setTimeout(r, LATENCY_MS));
  return value;
}

/* Parse at the boundary. Today the input is a fixture and TypeScript already
   guarantees the shape, so this is a no-op safety net; the moment these become
   real HTTP responses it is the thing that turns a drifted backend into a loud
   failure at the edge instead of `undefined` three components deep. */
async function checked<T>(route: string, schema: z.ZodType<T>, value: unknown): Promise<T> {
  if (LATENCY_MS > 0) await new Promise((r) => setTimeout(r, LATENCY_MS));
  return parseResponse(route, schema, value);
}

export class NotFoundError extends Error {
  constructor(what: string) {
    super(`${what} not found`);
    this.name = 'NotFoundError';
  }
}

/** GET /v1/orgs */
export const listOrgs = (): Promise<Org[]> => resolve(fx.ORGS);

/** GET /v1/org/members */
export const listMembers = (): Promise<Member[]> => resolve(fx.MEMBERS);

/** GET /v1/org/tokens */
export const listTokens = (): Promise<ApiToken[]> => resolve(fx.TOKENS);

/** GET /v1/org/limits */
export const getLimits = (): Promise<TenantLimits> => resolve(fx.LIMITS);

/** GET /v1/overview */
export const getOverview = (): Promise<OverviewStats> => resolve(fx.overview());

/** GET /v1/overview/activity */
export const getActivity = () => resolve(fx.activity());

/** GET /v1/environments — the organisation's ordered pipeline. */
export const listEnvironments = (): Promise<EnvironmentDef[]> =>
  checked('GET /v1/environments', z.array(environmentDefSchema), fx.ENVIRONMENTS);

/** GET /v1/workflows/:slug/refs — every stage, including the empty ones. */
export const listRefs = (slug: string): Promise<WorkflowRef[]> =>
  checked(`GET /v1/workflows/${slug}/refs`, z.array(workflowRefSchema), fx.refsFor(slug));

/** GET /v1/workflows */
export const listWorkflows = (): Promise<Workflow[]> => resolve(fx.WORKFLOWS);

/** GET /v1/workflows/:slug */
export async function getWorkflow(slug: string): Promise<Workflow> {
  const wf = fx.WORKFLOWS.find((w) => w.slug === slug);
  if (!wf) throw new NotFoundError(`workflow ${slug}`);
  return resolve(wf);
}

/** GET /v1/definitions */
export const listDefinitions = (): Promise<Definition[]> => resolve(fx.DEFINITIONS);

export interface RunQuery {
  workflow?: string;
  env?: string;
  state?: string;
  search?: string;
}

/** GET /v1/runs */
export async function listRuns(query: RunQuery = {}): Promise<Run[]> {
  const q = query.search?.trim().toLowerCase();
  const rows = fx.RUNS.filter((r) => {
    if (query.workflow && query.workflow !== 'all' && r.workflow !== query.workflow) return false;
    if (query.env && query.env !== 'all' && r.env !== query.env) return false;
    if (query.state && query.state !== 'all' && r.state !== query.state) return false;
    if (q && !r.id.toLowerCase().includes(q) && !r.workflowName.toLowerCase().includes(q)) {
      return false;
    }
    return true;
  }).sort((a, b) => Date.parse(b.startedAt) - Date.parse(a.startedAt));
  return checked('GET /v1/runs', z.array(runSchema), rows);
}

/** GET /v1/runs/:id */
export async function getRun(id: string): Promise<Run> {
  const run = fx.RUNS.find((r) => r.id === id);
  if (!run) throw new NotFoundError(`run ${id}`);
  return checked(`GET /v1/runs/${id}`, runSchema, run);
}

/** GET /v1/runs/:id/events */
export async function listEvents(id: string): Promise<RunEvent[]> {
  return checked(
    `GET /v1/runs/${id}/events`,
    z.array(runEventSchema) as unknown as z.ZodType<RunEvent[]>,
    fx.eventsFor(await getRun(id)),
  );
}

/** POST /v1/runs/:id/verify */
export async function verifyRun(id: string): Promise<VerifyResult> {
  return checked(
    `POST /v1/runs/${id}/verify`,
    verifyResultSchema as unknown as z.ZodType<VerifyResult>,
    fx.verifyFor(await getRun(id)),
  );
}

/** GET /v1/approvals */
export const listApprovals = (): Promise<Approval[]> => resolve(fx.APPROVALS);

/** GET /v1/secrets — metadata only; a value is never returned. */
export const listSecrets = (): Promise<Secret[]> =>
  checked('GET /v1/secrets', z.array(secretSchema) as unknown as z.ZodType<Secret[]>, fx.SECRETS);

/** The starter definition the editor opens with. GET /v1/definitions/:hash */
export const getDefinitionDraft = () => resolve(fx.STARTER_DEFINITION);

/** GET /v1/usage?range= — a metered rollup, not a fold over raw runs. */
export const getUsage = (range: UsageRange = '7d'): Promise<UsageReport> =>
  resolve(fx.usage(range));

/** GET /v1/logs — events across every run, newest first. */
export const listLogs = (query: LogQuery = {}): Promise<LogLine[]> =>
  resolve(fx.logLines(query));

/** GET /v1/definitions/:hash — the graph a run executed, not the current draft. */
export const getDefinition = (hash: string): Promise<WorkflowDefinition> =>
  resolve(fx.definitionFor(hash));

/** GET /v1/runs/:id/steps/:node — payloads and events for one step, on demand. */
export async function getStepDetail(runId: string, node: string): Promise<StepDetail> {
  return resolve(fx.stepDetail(await getRun(runId), node));
}
