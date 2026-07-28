/* The seam.

   Every screen reads through this module and nothing else. Today it resolves
   fixtures; when crates/api exists, each function becomes a fetch against the
   same /v1 route named in its comment and the rest of the app does not move.

   The UI calls the same endpoints the CLI does — there is no privileged
   internal route, so nothing may be added here that /v1 would not expose. */

import * as fx from './fixtures';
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
} from './types';

/** Stand-in for network latency so loading states are real during development. */
const LATENCY_MS = 0;

async function resolve<T>(value: T): Promise<T> {
  if (LATENCY_MS > 0) await new Promise((r) => setTimeout(r, LATENCY_MS));
  return value;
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
export const listEnvironments = (): Promise<EnvironmentDef[]> => resolve(fx.ENVIRONMENTS);

/** GET /v1/workflows/:slug/refs — every stage, including the empty ones. */
export const listRefs = (slug: string): Promise<WorkflowRef[]> =>
  resolve(fx.refsFor(slug));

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
  return resolve(rows);
}

/** GET /v1/runs/:id */
export async function getRun(id: string): Promise<Run> {
  const run = fx.RUNS.find((r) => r.id === id);
  if (!run) throw new NotFoundError(`run ${id}`);
  return resolve(run);
}

/** GET /v1/runs/:id/events */
export async function listEvents(id: string): Promise<RunEvent[]> {
  return resolve(fx.eventsFor(await getRun(id)));
}

/** POST /v1/runs/:id/verify */
export async function verifyRun(id: string): Promise<VerifyResult> {
  return resolve(fx.verifyFor(await getRun(id)));
}

/** GET /v1/approvals */
export const listApprovals = (): Promise<Approval[]> => resolve(fx.APPROVALS);

/** GET /v1/secrets — metadata only; a value is never returned. */
export const listSecrets = (): Promise<Secret[]> => resolve(fx.SECRETS);

/** The starter definition the editor opens with. GET /v1/definitions/:hash */
export const getDefinitionDraft = () => resolve(fx.STARTER_DEFINITION);
