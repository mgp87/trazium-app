/* Demonstration data. There is no backend yet (backend/ is a Cargo scaffold),
   so every screen runs on this module.

   Everything here is deterministic on purpose: the app server-renders, and
   random fixtures would produce a different tree on the server than on the
   client and blow up hydration. No Math.random, no Date.now — one fixed epoch
   and a seeded PRNG keyed by a stable string. */

import type {
  AlertEvent,
  AlertRule,
  ApiToken,
  Approval,
  Definition,
  Environment,
  EnvironmentDef,
  LogLine,
  LogQuery,
  Member,
  ModelUsage,
  NodeKind,
  Org,
  OverviewStats,
  PermissionMatrix,
  Project,
  Run,
  RunEvent,
  RunState,
  Schedule,
  Secret,
  TenantLimits,
  TriggerKind,
  UsageBucket,
  UsageRange,
  UsageReport,
  UsageSlice,
  VerifyResult,
  Viewer,
  Workflow,
  WorkflowDefinition,
  WorkflowRef,
} from './types'

/** The "now" every relative timestamp is measured from. */
export const EPOCH = Date.parse('2026-07-28T14:00:00.000Z')

const iso = (msAgo: number) => new Date(EPOCH - msAgo).toISOString()
const MIN = 60_000
const HOUR = 60 * MIN
const DAY = 24 * HOUR

/* --------------------------------------------------------------- entropy */

/** xmur3 string hash → 32-bit seed. */
function seedFrom(str: string): number {
  let h = 1779033703 ^ str.length
  for (let i = 0; i < str.length; i++) {
    h = Math.imul(h ^ str.charCodeAt(i), 3432918353)
    h = (h << 13) | (h >>> 19)
  }
  h ^= h >>> 16
  return h >>> 0
}

/** mulberry32 — small, fast, good enough for fixtures. */
function rng(seed: string) {
  let a = seedFrom(seed)
  return () => {
    a = (a + 0x6d2b79f5) | 0
    let t = Math.imul(a ^ (a >>> 15), 1 | a)
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296
  }
}

const HEX = '0123456789abcdef'

/** A truncated digest in the shape the UI shows: "b41f…9d2a". */
export function fakeHash(seed: string): string {
  const r = rng(seed)
  const chunk = () => Array.from({ length: 4 }, () => HEX[Math.floor(r() * 16)]).join('')
  return `${chunk()}…${chunk()}`
}

const pick = <T>(r: () => number, xs: readonly T[]): T => xs[Math.floor(r() * xs.length)]

const int = (r: () => number, lo: number, hi: number) => lo + Math.floor(r() * (hi - lo + 1))

/* ------------------------------------------------------------------- org */

export const ORGS: Org[] = [
  {
    id: 'org_9fk2',
    name: 'Northwind Talent',
    slug: 'northwind',
    plan: 'Early access',
  },
  {
    id: 'org_3ba7',
    name: 'Meridian Data',
    slug: 'meridian',
    plan: 'Early access',
  },
]

const PEOPLE = [
  {
    name: 'Daniela Okoye',
    email: 'd.okoye@northwind.example',
    role: 'owner' as const,
  },
  {
    name: 'Miguel Girón',
    email: 'm.giron@northwind.example',
    role: 'admin' as const,
  },
  {
    name: 'Priya Raman',
    email: 'p.raman@northwind.example',
    role: 'developer' as const,
  },
  {
    name: 'Tomas Lindqvist',
    email: 't.lindqvist@northwind.example',
    role: 'developer' as const,
  },
  {
    name: 'Aisha Bakr',
    email: 'a.bakr@northwind.example',
    role: 'auditor' as const,
  },
  {
    name: 'Ruth Vermeer',
    email: 'r.vermeer@ext-audit.example',
    role: 'auditor' as const,
  },
]

export const MEMBERS: Member[] = PEOPLE.map((p, i) => ({
  id: `mem_${i}`,
  name: p.name,
  email: p.email,
  role: p.role,
  lastActive: iso(int(rng(`active${i}`), 3, 400) * MIN),
  status: i === 5 ? 'invited' : 'active',
}))

export const TOKENS: ApiToken[] = [
  {
    id: 'tok_ci',
    name: 'github-actions / main',
    prefix: 'trz_live_9f3a',
    scopes: ['read', 'write', 'deploy'],
    createdBy: 'm.giron',
    createdAt: iso(64 * DAY),
    lastUsedAt: iso(41 * MIN),
    expiresAt: null,
  },
  {
    id: 'tok_local',
    name: 'priya / laptop',
    prefix: 'trz_live_c204',
    scopes: ['read', 'write'],
    createdBy: 'p.raman',
    createdAt: iso(12 * DAY),
    lastUsedAt: iso(6 * HOUR),
    expiresAt: iso(-78 * DAY),
  },
  {
    id: 'tok_audit',
    name: 'external audit / read-only',
    prefix: 'trz_live_5ad9',
    scopes: ['read'],
    createdBy: 'd.okoye',
    createdAt: iso(3 * DAY),
    lastUsedAt: null,
    expiresAt: iso(-27 * DAY),
  },
]

/* ---------------------------------------------------------- environments */

/* Environments are configured by the customer, not by us. This seed happens to
   be seven, because anything that renders a pipeline has to survive one longer
   than the obvious three — but the count, the names and the order are all
   editable, and only `draft` and `prod` are required to exist. */
export const ENVIRONMENTS: EnvironmentDef[] = [
  {
    slug: 'draft',
    name: 'Draft',
    rank: 0,
    kind: 'draft',
    mandatory: true,
    description: 'Where every workflow starts. The working copy in the editor; holds no pointer.',
  },
  {
    slug: 'dev',
    name: 'Development',
    rank: 1,
    kind: 'standard',
    mandatory: false,
    description: 'Whatever is being worked on.',
  },
  {
    slug: 'qa',
    name: 'QA',
    rank: 2,
    kind: 'standard',
    mandatory: false,
    description: 'Automated suites run here.',
  },
  {
    slug: 'staging',
    name: 'Staging',
    rank: 3,
    kind: 'standard',
    mandatory: false,
    description: 'Production-shaped data, production-shaped limits.',
  },
  {
    slug: 'uat',
    name: 'UAT',
    rank: 4,
    kind: 'standard',
    mandatory: false,
    description: 'Where the business signs off.',
  },
  {
    slug: 'preprod',
    name: 'Pre-production',
    rank: 5,
    kind: 'protected',
    mandatory: false,
    description: 'Final rehearsal. Promotion requires confirmation.',
  },
  {
    slug: 'prod',
    name: 'Production',
    rank: 6,
    kind: 'protected',
    mandatory: true,
    description: 'Live. Promotion requires confirmation.',
  },
]

/** Promotable environments, in configured order. Draft is the source, never a target. */
export const PIPELINE = ENVIRONMENTS.filter((e) => e.kind !== 'draft')

/**
 * The next environment a definition can be promoted into: the first stage in
 * the configured order that does not already hold the given hash. Promotion
 * follows the order the customer set, so this is computed, never hardcoded.
 */
export function nextTarget(refs: WorkflowRef[], hash: string): EnvironmentDef | undefined {
  const holds = new Set(refs.filter((r) => r.hash === hash).map((r) => r.env))
  return PIPELINE.find((env) => !holds.has(env.slug))
}

/* ------------------------------------------------------------- workflows */

type WfSeed = {
  slug: string
  name: string
  description: string
  trigger: TriggerKind
  envs: Environment[]
  runs: number
  fails: number
}

const WF_SEEDS: WfSeed[] = [
  {
    slug: 'recruiting-screen',
    name: 'Recruiting screen',
    description:
      'Scores an inbound application against the role brief, then parks for a recruiter decision.',
    trigger: 'webhook',
    envs: ['dev', 'qa', 'staging', 'uat', 'preprod', 'prod'],
    runs: 148,
    fails: 3,
  },
  {
    slug: 'invoice-triage',
    name: 'Invoice triage',
    description:
      'Extracts totals and counterparties from supplier PDFs and files them into the ledger sheet.',
    trigger: 'cron',
    envs: ['dev', 'qa', 'staging', 'prod'],
    runs: 96,
    fails: 1,
  },
  {
    slug: 'support-escalation',
    name: 'Support escalation',
    description:
      'Classifies inbound tickets and escalates anything matching the regulated-customer policy.',
    trigger: 'webhook',
    envs: ['dev', 'qa', 'staging', 'uat', 'preprod', 'prod'],
    runs: 212,
    fails: 7,
  },
  {
    slug: 'contract-review',
    name: 'Contract review',
    description:
      'Agent loop over a clause library; every recommendation requires counsel approval before it lands.',
    trigger: 'manual',
    envs: ['dev', 'qa', 'staging'],
    runs: 24,
    fails: 0,
  },
  {
    slug: 'kyc-refresh',
    name: 'KYC refresh',
    description: 'Periodic re-verification of counterparty records against the sanctions feed.',
    trigger: 'cron',
    envs: ['dev', 'qa', 'staging', 'uat', 'prod'],
    runs: 61,
    fails: 2,
  },
  {
    slug: 'model-eval-nightly',
    name: 'Nightly model eval',
    description: 'Replays a fixed evaluation set against the pinned model and records the deltas.',
    trigger: 'cron',
    envs: ['dev'],
    runs: 7,
    fails: 0,
  },
]

export const WORKFLOWS: Workflow[] = WF_SEEDS.map((w) => {
  const r = rng(`wf${w.slug}`)
  const refs: Partial<Record<Environment, string>> = {}
  for (const env of w.envs) refs[env] = fakeHash(`${w.slug}:${env}`)
  return {
    slug: w.slug,
    name: w.name,
    description: w.description,
    trigger: w.trigger,
    revision: int(r, 3, 24),
    refs,
    runs24h: Math.round(w.runs / 7),
    failures24h: w.fails > 2 ? 1 : 0,
    lastRunAt: iso(int(r, 4, 600) * MIN),
    updatedBy: pick(r, ['m.giron', 'p.raman', 'd.okoye', 't.lindqvist']),
    updatedAt: iso(int(r, 1, 40) * DAY),
    _totalRuns: w.runs,
    _totalFails: w.fails,
  } as Workflow & { _totalRuns: number; _totalFails: number }
})

export const DEFINITIONS: Definition[] = WF_SEEDS.flatMap((w) => {
  const r = rng(`def${w.slug}`)
  return Array.from({ length: 3 }, (_, v) => ({
    hash: v === 0 ? fakeHash(`${w.slug}:prod`) : fakeHash(`${w.slug}:v${v}`),
    kind: 'workflow' as const,
    name: w.name,
    createdBy: pick(r, ['m.giron', 'p.raman', 'd.okoye']),
    createdAt: iso((v * 9 + int(r, 1, 6)) * DAY),
    refs: v === 0 ? (w.envs.slice(0, 1) as Environment[]) : [],
    nodeCount: int(r, 4, 9),
  }))
})

/** The full pipeline for one workflow: every stage, whether or not it holds a
    pointer, so the UI can show the gaps rather than hiding them. */
export function refsFor(workflowSlug: string): WorkflowRef[] {
  const seed = WF_SEEDS.find((w) => w.slug === workflowSlug)
  const r = rng(`refs${workflowSlug}`)
  const deployed = new Set(seed?.envs ?? [])

  /* The newest definition sits at the lowest deployed rank; everything above
     it is that many promotions behind. */
  const ranks = PIPELINE.filter((e) => deployed.has(e.slug)).map((e) => e.rank)
  const newestRank = ranks.length ? Math.min(...ranks) : Number.POSITIVE_INFINITY

  return PIPELINE.map((env) => {
    if (!deployed.has(env.slug)) {
      return {
        env: env.slug,
        hash: null,
        previousHash: null,
        updatedBy: null,
        updatedAt: null,
        behind: 0,
      }
    }
    const behind = Math.max(
      0,
      PIPELINE.filter((e) => deployed.has(e.slug) && e.rank >= newestRank && e.rank < env.rank)
        .length,
    )
    return {
      env: env.slug,
      hash: fakeHash(`${workflowSlug}:${env.slug}`),
      previousHash: behind > 0 ? fakeHash(`${workflowSlug}:${env.slug}:prev`) : null,
      updatedBy: pick(r, ['m.giron', 'p.raman', 'd.okoye', 't.lindqvist']),
      updatedAt: iso(int(r, 1, 30) * DAY),
      behind,
    }
  })
}

/* ------------------------------------------------------------------ runs */

const STATE_WEIGHTS: [RunState, number][] = [
  ['completed', 0.7],
  ['failed', 0.09],
  ['waiting_approval', 0.08],
  ['running', 0.07],
  ['cancelled', 0.04],
  ['pending', 0.02],
]

function stateFor(r: () => number): RunState {
  const x = r()
  let acc = 0
  for (const [s, w] of STATE_WEIGHTS) {
    acc += w
    if (x < acc) return s
  }
  return 'completed'
}

const ULID = '0123456789ABCDEFGHJKMNPQRSTVWXYZ'

function runId(seed: string): string {
  const r = rng(seed)
  return Array.from({ length: 16 }, () => ULID[Math.floor(r() * 32)]).join('')
}

/** Runs whose chain has been tampered with — the whole point of the product. */
const DIVERGENT = new Set([4, 37])

export const RUNS: Run[] = Array.from({ length: 64 }, (_, i) => {
  const r = rng(`run${i}`)
  const wf = WF_SEEDS[Math.floor(r() * WF_SEEDS.length)]
  const state = i === 0 ? 'running' : DIVERGENT.has(i) ? 'completed' : stateFor(r)
  const startedMsAgo = int(r, 5, 60 * 24 * 6) * MIN
  const durationMs =
    state === 'running' || state === 'pending' || state === 'waiting_approval'
      ? null
      : int(r, 900, 240_000)
  const verified = r() < 0.55 || DIVERGENT.has(i)
  const id = runId(`run${i}`)
  return {
    id,
    workflow: wf.slug,
    workflowName: wf.name,
    env: pick(r, wf.envs),
    defHash: fakeHash(`${wf.slug}:${pick(r, wf.envs)}`),
    state,
    trigger: wf.trigger,
    startedAt: iso(startedMsAgo),
    endedAt: durationMs === null ? null : iso(startedMsAgo - durationMs),
    durationMs,
    steps: int(r, 4, 22),
    chainOk: DIVERGENT.has(i) ? false : verified ? true : null,
    divergesAt: DIVERGENT.has(i) ? 144 : null,
    costUsd: Math.round(r() * 340) / 100,
    tokens: int(r, 400, 48_000),
    /* One of the failures has a second attempt after it, so the parent/child
       link is something a screen can be built against before a real replay
       exists to look at. */
    parentRunId: i === 12 ? runId('run11') : null,
    resumedFrom: i === 12 ? 146 : null,
  }
})

/* ---------------------------------------------------------------- events */

/** Events are derived from the run, so a run id always yields the same chain. */
export function eventsFor(run: Run): RunEvent[] {
  const out: RunEvent[] = []
  const base = 139
  const startMs = Date.parse(run.startedAt)

  const push = (
    type: RunEvent['type'],
    actor: string,
    node: string | null,
    offsetMs: number,
    bytes: number,
  ) => {
    const seq = base + out.length
    const prev = out.length === 0 ? '—' : out[out.length - 1].eventHash
    const eventHash = fakeHash(`${run.id}:${seq}`)
    out.push({
      seq,
      runId: run.id,
      type,
      actor,
      node,
      payloadHash: fakeHash(`${run.id}:p${seq}`),
      prevHash: prev,
      eventHash,
      createdAt: new Date(startMs + offsetMs).toISOString(),
      payloadBytes: bytes,
      payload: samplePayload(type, node, run, seq),
    })
  }

  push('run.started', `trigger:${run.trigger}`, null, 0, 214)
  push('step.started', 'runtime', 'fetch_application', 120, 96)
  push('step.completed', 'runtime', 'fetch_application', 940, 8_412)
  /* The agent, turn by turn: it thinks, reaches for one of the nodes it points
     at, is told what came back, and thinks again. The tool's events name the
     tool rather than the agent, because a tool call is an ordinary step run by
     the same code — which is what the turns view puts back together. */
  push('step.started', 'runtime', 'screen', 1_100, 4_209)
  push('llm.called', 'provider:anthropic', 'screen', 2_200, 2_884)
  push('agent.decision', 'node:screen', 'screen', 2_240, 1_002)
  push('step.started', 'runtime', 'clause_lookup', 2_300, 412)
  push('step.completed', 'runtime', 'clause_lookup', 2_980, 3_140)
  push('llm.called', 'provider:anthropic', 'screen', 3_900, 2_301)
  push('agent.decision', 'node:screen', 'screen', 3_940, 1_014)
  push('step.started', 'runtime', 'score_candidate', 4_000, 388)
  push('step.completed', 'runtime', 'score_candidate', 4_120, 296)
  push('llm.called', 'provider:anthropic', 'screen', 4_800, 1_902)
  push('agent.decision', 'node:screen', 'screen', 4_840, 986)
  push('step.completed', 'runtime', 'screen', 4_900, 6_120)

  push('step.started', 'runtime', 'approve', 4_560, 320)

  if (run.state === 'waiting_approval') {
    push('approval.requested', 'node:approve', 'approve', 4_600, 640)
    return out
  }

  if (run.state === 'cancelled') {
    push('run.cancelled', 'user:m.giron', null, 5_000, 180)
    return out
  }

  push('approval.requested', 'node:approve', 'approve', 4_600, 640)
  push('approval.granted', 'user:d.okoye', 'approve', 128_400, 712)
  push('step.completed', 'runtime', 'approve', 128_500, 480)
  push('step.started', 'runtime', 'notify_recruiter', 128_700, 96)

  if (run.state === 'failed') {
    push('step.failed', 'runtime', 'notify_recruiter', 129_800, 402)
    push('run.failed', 'runtime', 'notify_recruiter', 129_900, 402)
  } else if (run.state !== 'running' && run.state !== 'pending') {
    push('step.completed', 'runtime', 'notify_recruiter', 130_100, 264)
    push('run.completed', 'runtime', null, 130_400, 264)
  }

  // The tamper: one stored hash no longer matches its recomputed value.
  if (run.divergesAt !== null) {
    const target = out.find((e) => e.type === 'approval.granted')
    if (target) target.recomputedHash = fakeHash(`${run.id}:recomputed`)
  }

  return out
}

/* One entry per turn the agent took. The rationale is what the model said on
   its way to deciding; the whole of it lives in the step's transcript, which is
   what the turns view prefers when it has it. */
const AGENT_TURNS: Array<Record<string, unknown>> = [
  {
    iteration: 1,
    tool: 'clause_lookup',
    rationale:
      'The role brief mentions a regulated-sector clause I should read before scoring anything.',
    tokens_spent: 1_204,
  },
  {
    iteration: 2,
    tool: 'score_candidate',
    rationale:
      'Clause 4.2 requires three years of regulated-sector delivery. The CV evidences eleven months, so this scores low rather than failing outright.',
    tokens_spent: 2_611,
  },
  {
    iteration: 3,
    tool: null,
    rationale: 'That is enough to answer.',
    tokens_spent: 3_402,
  },
]

/** Which turn a decision at this seq belongs to — decisions come in order. */
function turnAt(seq: number): number {
  return AGENT_DECISION_SEQS.indexOf(seq)
}

/* The offsets of the three `agent.decision` pushes within a run's chain, which
   is the only thing tying a payload back to its turn in fixture data. */
const AGENT_DECISION_SEQS = [144, 148, 152]

function samplePayload(
  type: RunEvent['type'],
  node: string | null,
  run: Run,
  seq: number,
): Record<string, unknown> {
  /* The agent's own step, which carries the whole transcript and the answer —
     the two things a turns view prefers over the truncated copy in each
     decision event. */
  if (node === 'screen' && type === 'step.completed') {
    return {
      type: 'model.agent',
      output: {
        answer:
          'Score 41 of 100. Clause 4.2 asks for three years of regulated-sector delivery; this candidate evidences eleven months, so the gap is experience rather than fit.',
        iterations: AGENT_TURNS.length,
        tokens: 3_402,
        transcript: AGENT_TURNS.map((turn) => ({
          iteration: turn.iteration,
          text: turn.rationale,
          tool: turn.tool,
        })),
      },
      branch: 'default',
    }
  }

  switch (type) {
    case 'run.started':
      return {
        run_id: run.id,
        workflow: run.workflow,
        env: run.env,
        def_hash: run.defHash,
      }
    case 'step.started':
      return {
        type: 'connection.http',
        input: { application_id: 8841, source: 'careers-site' },
        config: { url: 'https://api.example/applications/8841', method: 'GET' },
      }
    case 'step.completed':
      return {
        type: 'connection.http',
        output: { status: 200, candidate: 'A. Okonkwo', years_regulated: 0.9 },
        branch: 'default',
      }
    case 'step.failed':
      return {
        type: 'connection.email',
        error: 'the recruiter mailbox refused the message: 550 unknown recipient',
      }
    case 'llm.called':
      return {
        model: 'claude-sonnet-4-5',
        input_tokens: 3211,
        output_tokens: 604,
        latency_ms: 3280,
      }
    case 'agent.decision':
      return AGENT_TURNS[turnAt(seq)] ?? AGENT_TURNS[0]
    case 'approval.granted':
      return {
        step: 'approve',
        actor: 'user:d.okoye',
        reason: 'Transcript reviewed; outcome consistent with the role brief.',
      }
    case 'run.failed':
      return {
        error: 'the recruiter mailbox refused the message: 550 unknown recipient',
      }
    default:
      return { seq }
  }
}

export function verifyFor(run: Run): VerifyResult {
  const failed = run.chainOk === false
  return {
    runId: run.id,
    chainHead: fakeHash(`${run.id}:head`),
    ranAt: iso(2 * MIN),
    exitCode: failed ? 1 : 0,
    checks: [
      {
        name: 'chain.walk',
        verdict: failed ? 'fail' : 'pass',
        detail: failed
          ? `Recomputed hash at seq ${run.divergesAt} does not match the stored value.`
          : 'Every hash recomputes from the first event forward.',
      },
      {
        name: 'definition.resolve',
        verdict: 'pass',
        detail: `Definition ${run.defHash} resolved.`,
      },
      {
        name: 'oversight.attest',
        verdict: 'pass',
        detail: 'All human decisions carry an actor and a reason.',
      },
      {
        name: 'secrets.redact',
        verdict: 'pass',
        detail: 'No secret value appears in any payload.',
      },
      {
        name: 'export.manifest',
        verdict: 'pass',
        detail: 'Manifest digests agree with the payload store.',
      },
    ],
  }
}

/* ------------------------------------------------------------- approvals */

/* Question and rationale travel together. They were split before, so an
   invoice-filing decision was justified with a candidate's interview score —
   the one thing an approval screen must never do is show a reason that belongs
   to a different decision. */
const DECISIONS = [
  {
    question: 'Reject this candidate and send the templated response?',
    summary:
      'Agent scored 41/100 against the role brief. Cited 11 months regulated-sector delivery against a 3-year requirement.',
  },
  {
    question: 'File this invoice against the disputed-supplier ledger?',
    summary:
      'Extracted total is €48,210 against a €31,000 purchase order. The supplier is flagged in an open dispute opened 34 days ago.',
  },
  {
    question: 'Escalate this ticket to the regulated-customer queue?',
    summary:
      'Classifier matched the regulated-customer policy on two of three signals. The account tier could not be confirmed from the payload.',
  },
  {
    question: 'Send the drafted clause amendment to counsel?',
    summary:
      'The agent rewrote the liability cap from unlimited to 12 months of fees. Every recommendation in this workflow requires counsel approval before it lands.',
  },
]

export const APPROVALS: Approval[] = RUNS.filter((r) => r.state === 'waiting_approval').map(
  (run, i) => {
    const r = rng(`ap${run.id}`)
    const waitingMs = int(r, 4, 2600) * MIN
    const decision = DECISIONS[i % DECISIONS.length]
    return {
      runId: run.id,
      /* The approval sits at the run's own step count, not at a constant: two
         runs of different lengths parking at the same `seq` is not a thing the
         log can produce. */
      seq: run.steps,
      workflow: run.workflow,
      workflowName: run.workflowName,
      env: run.env,
      node: 'approve',
      question: decision.question,
      requestedAt: iso(waitingMs),
      waitingMs,
      summary: decision.summary,
    }
  },
)

/* --------------------------------------------------------------- secrets */

export const SECRETS: Secret[] = [
  {
    name: 'anthropic_api_key',
    kind: 'credential',
    provider: 'anthropic',
    updatedBy: 'm.giron',
    updatedAt: iso(51 * DAY),
    lastUsedAt: iso(9 * MIN),
    referencedBy: ['recruiting-screen', 'support-escalation', 'contract-review'],
    setIn: ['dev', 'qa', 'staging', 'uat', 'preprod', 'prod'],
  },
  {
    name: 'openai_api_key',
    kind: 'credential',
    provider: 'openai',
    updatedBy: 'm.giron',
    updatedAt: iso(51 * DAY),
    lastUsedAt: iso(3 * DAY),
    referencedBy: ['model-eval-nightly'],
    setIn: ['dev', 'qa'],
  },
  {
    name: 'slack_bot_token',
    kind: 'secret',
    updatedBy: 'p.raman',
    updatedAt: iso(22 * DAY),
    lastUsedAt: iso(41 * MIN),
    referencedBy: ['recruiting-screen', 'support-escalation'],
    setIn: ['dev', 'qa', 'staging', 'uat', 'prod'],
  },
  {
    name: 'sheets_service_account',
    kind: 'credential',
    provider: 'google',
    updatedBy: 'd.okoye',
    updatedAt: iso(88 * DAY),
    lastUsedAt: iso(11 * HOUR),
    referencedBy: ['invoice-triage'],
    setIn: ['dev', 'qa', 'staging', 'prod'],
  },
  {
    name: 'sanctions_feed_key',
    kind: 'secret',
    updatedBy: 't.lindqvist',
    updatedAt: iso(6 * DAY),
    lastUsedAt: iso(19 * HOUR),
    referencedBy: ['kyc-refresh'],
    setIn: ['dev', 'qa', 'staging', 'uat', 'prod'],
  },
  {
    name: 'legacy_crm_token',
    kind: 'secret',
    updatedBy: 'p.raman',
    updatedAt: iso(190 * DAY),
    lastUsedAt: null,
    referencedBy: [],
    setIn: [],
  },
]

export const LIMITS: TenantLimits = {
  concurrency: { used: 3, limit: 10 },
  runsThisMonth: { used: 1_284, limit: 5_000 },
  retentionDays: 90,
  maxRunMinutes: 30,
  maxStepPayloadMb: 10,
  maxSteps: 500,
}

/* --------------------------------------------------------------- derived */

export function overview(inScope: (slug: string) => boolean = () => true): OverviewStats {
  const since = EPOCH - DAY
  /* Folded from the same rows the tables below the figures render, so a scoped
     overview can never disagree with the scoped list underneath it. */
  const runs = RUNS.filter((r) => inScope(r.workflow))
  const recent = runs.filter((r) => Date.parse(r.startedAt) >= since)
  return {
    runs24h: recent.length,
    failures24h: recent.filter((r) => r.state === 'failed').length,
    awaitingApproval: APPROVALS.filter((a) => inScope(a.workflow)).length,
    verified: runs.filter((r) => r.chainOk === true).length,
    divergences: runs.filter((r) => r.chainOk === false).length,
    spendUsd30d: Math.round(runs.reduce((a, r) => a + r.costUsd, 0) * 100) / 100,
  }
}

/** Runs per hour over the last 24h, for the activity strip. */
export function activity(
  inScope: (slug: string) => boolean = () => true,
): { hour: number; total: number; failed: number }[] {
  return Array.from({ length: 24 }, (_, i) => {
    const hi = EPOCH - i * HOUR
    const lo = hi - HOUR
    const inBucket = RUNS.filter((r) => {
      if (!inScope(r.workflow)) return false
      const t = Date.parse(r.startedAt)
      return t > lo && t <= hi
    })
    return {
      hour: 23 - i,
      total: inBucket.length,
      failed: inBucket.filter((r) => r.state === 'failed').length,
    }
  }).reverse()
}

/* ---------------------------------------------------------------- usage

   These are rollups, the shape a metering endpoint returns — not something
   folded out of RUNS. Sixty-four demonstration runs would make a thirty-day
   dashboard look like an empty warehouse, and in production nobody aggregates
   a month of raw events in a browser anyway. The generator is seeded per
   bucket so the same range always renders the same numbers. */

/** Dollars per million tokens, as billed by each provider. */
const MODEL_CATALOGUE = [
  {
    model: 'claude-sonnet-4-5',
    provider: 'Anthropic',
    priceIn: 3,
    priceOut: 15,
    weight: 0.44,
  },
  {
    model: 'claude-haiku-4-5',
    provider: 'Anthropic',
    priceIn: 1,
    priceOut: 5,
    weight: 0.24,
  },
  {
    model: 'gpt-4.1-mini',
    provider: 'OpenAI',
    priceIn: 0.4,
    priceOut: 1.6,
    weight: 0.16,
  },
  {
    model: 'gemini-2.5-flash',
    provider: 'Google',
    priceIn: 0.3,
    priceOut: 2.5,
    weight: 0.1,
  },
  {
    model: 'llama-3.3-70b',
    provider: 'Groq',
    priceIn: 0.59,
    priceOut: 0.79,
    weight: 0.06,
  },
]

const RANGE_SPEC: Record<UsageRange, { buckets: number; step: number; grain: 'hour' | 'day' }> = {
  '24h': { buckets: 24, step: HOUR, grain: 'hour' },
  '7d': { buckets: 7, step: DAY, grain: 'day' },
  '30d': { buckets: 30, step: DAY, grain: 'day' },
}

const round2 = (n: number) => Math.round(n * 100) / 100

/** Percentile over a sorted array, nearest-rank. Small arrays, so no interpolation. */
function percentile(sorted: number[], p: number): number {
  if (sorted.length === 0) return 0
  const i = Math.min(sorted.length - 1, Math.ceil((p / 100) * sorted.length) - 1)
  return sorted[i]
}

export function usage(
  range: UsageRange = '7d',
  scoped: (slug: string) => boolean = () => true,
): UsageReport {
  const { buckets: n, step, grain } = RANGE_SPEC[range]
  const to = EPOCH
  const from = to - n * step
  const perBucket = grain === 'hour' ? 1 : 24

  const buckets: UsageBucket[] = Array.from({ length: n }, (_, i) => {
    const r = rng(`usage:${range}:${i}`)
    const start = from + i * step
    /* Weekday shape: weekends run roughly a third of a weekday's traffic, and
       the load climbs across the working day. Without it every bucket is the
       same height and the chart says nothing. */
    const d = new Date(start)
    const weekend = d.getUTCDay() === 0 || d.getUTCDay() === 6
    const hourly =
      grain === 'hour' ? 0.45 + 0.55 * Math.sin((Math.PI * ((d.getUTCHours() + 20) % 24)) / 24) : 1
    const base = (weekend ? 0.34 : 1) * hourly * perBucket * int(r, 26, 44)
    const runs = Math.max(1, Math.round(base * (0.85 + r() * 0.3)))
    const failed = Math.round(runs * (0.012 + r() * 0.03))
    const tokensIn = Math.round(runs * int(r, 900, 2600))
    const tokensOut = Math.round(tokensIn * (0.22 + r() * 0.18))
    return {
      start: new Date(start).toISOString(),
      runs,
      failed,
      approvals: Math.round(runs * (0.03 + r() * 0.05)),
      p50Ms: int(r, 2200, 5200),
      p95Ms: int(r, 9000, 26_000),
      costUsd: round2((tokensIn / 1e6) * 2.1 + (tokensOut / 1e6) * 9.4 + runs * 0.0016),
      tokensIn,
      tokensOut,
    }
  })

  const sum = (f: (b: UsageBucket) => number) => buckets.reduce((a, b) => a + f(b), 0)
  const p50s = buckets.map((b) => b.p50Ms).sort((a, b) => a - b)
  const p95s = buckets.map((b) => b.p95Ms).sort((a, b) => a - b)
  const totalRuns = sum((b) => b.runs)
  const totalCost = round2(sum((b) => b.costUsd))

  /* Slices are shares of the same totals, so the parts add up to the whole —
     a breakdown that does not reconcile with the headline is worse than none. */
  const slice = (seed: string, entries: { key: string; label: string }[]): UsageSlice[] => {
    const r = rng(`slice:${range}:${seed}`)
    const weights = entries.map(() => 0.2 + r())
    const total = weights.reduce((a, w) => a + w, 0)
    return entries
      .map((e, i) => {
        const share = weights[i] / total
        const runs = Math.round(totalRuns * share)
        return {
          key: e.key,
          label: e.label,
          runs,
          failed: Math.round(runs * (0.01 + r() * 0.035)),
          p95Ms: int(r, 6000, 30_000),
          costUsd: round2(totalCost * share),
          share,
        }
      })
      .sort((a, b) => b.costUsd - a.costUsd)
  }

  const models: ModelUsage[] = MODEL_CATALOGUE.map((mdl, i) => {
    const r = rng(`model:${range}:${mdl.model}`)
    const tokensIn = Math.round(sum((b) => b.tokensIn) * mdl.weight)
    const tokensOut = Math.round(sum((b) => b.tokensOut) * mdl.weight)
    const cachedTokensIn = Math.round(tokensIn * (0.18 + r() * 0.4))
    const calls = Math.max(1, Math.round(totalRuns * mdl.weight * (0.6 + r() * 1.4)))
    /* Cached input tokens bill at a tenth of the list rate on every provider
       here, which is why the saving is worth showing next to the spend. */
    const costUsd =
      ((tokensIn - cachedTokensIn) / 1e6) * mdl.priceIn +
      (cachedTokensIn / 1e6) * mdl.priceIn * 0.1 +
      (tokensOut / 1e6) * mdl.priceOut
    const uncachedCostUsd = (tokensIn / 1e6) * mdl.priceIn + (tokensOut / 1e6) * mdl.priceOut
    return {
      model: mdl.model,
      provider: mdl.provider,
      calls,
      tokensIn,
      tokensOut,
      cachedTokensIn,
      priceIn: mdl.priceIn,
      priceOut: mdl.priceOut,
      costUsd: round2(costUsd),
      uncachedCostUsd: round2(uncachedCostUsd),
      avgOutPerCall: Math.round(tokensOut / calls),
      _i: i,
    }
  }).map(({ _i, ...m }) => m)

  /* Month to date, then straight line to month end at the observed daily rate.
     One multiplication, reproducible by hand from the two numbers shown. */
  const day = new Date(EPOCH)
  const daysElapsed = day.getUTCDate()
  const daysInMonth = new Date(
    Date.UTC(day.getUTCFullYear(), day.getUTCMonth() + 1, 0),
  ).getUTCDate()
  const basisDays = Math.max(1, (n * step) / DAY)
  const dailyCost = totalCost / basisDays
  const dailyRuns = totalRuns / basisDays

  /* Scope. Every other list in the app narrows to the project scope; a spend
     figure that silently kept counting the whole organisation would be the
     one screen that lies. The workflow slices are the ground truth: drop the
     out-of-scope rows, and their combined share scales the buckets, the
     models and the projection, so the breakdown still reconciles with the
     headline it sits under. */
  const wfAll = slice(
    'wf',
    WF_SEEDS.map((w) => ({ key: w.slug, label: w.name })),
  )
  const wfKept = wfAll.filter((s) => scoped(s.key))
  const share = wfKept.reduce((a, s) => a + s.share, 0) || 1
  const at = (v: number) => Math.round(v * share)
  const at2 = (v: number) => round2(v * share)

  const scopedBuckets = buckets.map((b) => ({
    ...b,
    runs: at(b.runs),
    failed: at(b.failed),
    approvals: at(b.approvals),
    costUsd: at2(b.costUsd),
    tokensIn: at(b.tokensIn),
    tokensOut: at(b.tokensOut),
  }))

  return {
    range,
    from: new Date(from).toISOString(),
    to: new Date(to).toISOString(),
    grain,
    buckets: scopedBuckets,
    totals: {
      runs: at(totalRuns),
      failed: at(sum((b) => b.failed)),
      approvals: at(sum((b) => b.approvals)),
      costUsd: at2(totalCost),
      tokensIn: at(sum((b) => b.tokensIn)),
      tokensOut: at(sum((b) => b.tokensOut)),
      p50Ms: percentile(p50s, 50),
      p95Ms: percentile(p95s, 95),
      verified: at(Math.round(totalRuns * 0.82)),
      divergences: RUNS.filter((r) => r.chainOk === false && scoped(r.workflow)).length,
    },
    byWorkflow: wfKept.map((s) => ({ ...s, share: s.share / share })),
    byEnvironment: slice(
      'env',
      PIPELINE.map((e) => ({ key: e.slug, label: e.name })),
    ).map((s) => ({ ...s, runs: at(s.runs), failed: at(s.failed), costUsd: at2(s.costUsd) })),
    byTrigger: slice('trg', [
      { key: 'webhook', label: 'webhook' },
      { key: 'cron', label: 'cron' },
      { key: 'manual', label: 'manual' },
    ]).map((s) => ({ ...s, runs: at(s.runs), failed: at(s.failed), costUsd: at2(s.costUsd) })),
    models: models
      .map((mdl) => {
        const calls = Math.max(1, at(mdl.calls))
        const tokensOut = at(mdl.tokensOut)
        return {
          ...mdl,
          calls,
          tokensIn: at(mdl.tokensIn),
          tokensOut,
          cachedTokensIn: at(mdl.cachedTokensIn),
          costUsd: at2(mdl.costUsd),
          uncachedCostUsd: at2(mdl.uncachedCostUsd),
          avgOutPerCall: Math.round(tokensOut / calls),
        }
      })
      .sort((a, b) => b.costUsd - a.costUsd),
    projection: {
      costUsd: at2(dailyCost * daysInMonth),
      runs: at(dailyRuns * daysInMonth),
      basisDays,
      monthToDateUsd: at2(dailyCost * daysElapsed),
    },
  }
}

/* ------------------------------------------------------------ definitions
   for a run */

/**
 * The definition a run executed, by hash.
 *
 * A run always renders against the graph it ran, not against whatever the
 * editor holds now — that is the whole reason a definition is content
 * addressed. The demonstration org has one graph, so this returns it for any
 * hash; the real endpoint resolves the hash.
 */
export function definitionFor(_hash: string): WorkflowDefinition {
  return STARTER_DEFINITION
}

/** One step's payloads and events. Loaded when a step is opened, never before. */
export function stepDetail(run: Run, node: string) {
  const events = eventsFor(run).filter((e) => e.node === node)
  const inputEvent = events.find((e) => e.type === 'step.started')
  const outputEvent = [...events]
    .reverse()
    .find((e) => e.type === 'step.completed' || e.type === 'step.failed')
  return {
    node,
    input: inputEvent?.payload ?? null,
    output: outputEvent?.payload ?? null,
    events,
  }
}

/* ----------------------------------------------------------------- logs */

/** Every event across every run, newest first. The backend paginates; here the
    whole set is small enough to filter in place. */
export function logLines(query: LogQuery = {}): LogLine[] {
  const q = query.q?.trim().toLowerCase()
  const out: LogLine[] = []

  for (const run of RUNS) {
    if (query.workflow && run.workflow !== query.workflow) continue
    if (query.env && run.env !== query.env) continue
    if (query.divergedOnly && run.chainOk !== false) continue

    for (const ev of eventsFor(run)) {
      if (query.type && ev.type !== query.type) continue
      if (
        q &&
        !`${ev.type} ${ev.node ?? ''} ${ev.actor} ${run.id} ${run.workflowName}`
          .toLowerCase()
          .includes(q)
      )
        continue
      out.push({
        ...ev,
        workflow: run.workflow,
        workflowName: run.workflowName,
        env: run.env,
        runState: run.state,
      })
    }
  }

  out.sort((a, b) => Date.parse(b.createdAt) - Date.parse(a.createdAt))
  return query.limit ? out.slice(0, query.limit) : out
}

/* ----------------------------------------------------- editor definition */

export const STARTER_DEFINITION: WorkflowDefinition = {
  version: 1,
  name: 'recruiting-screen',
  nodes: [
    {
      id: 'inbound',
      kind: 'trigger.webhook',
      x: 0,
      y: 120,
      config: { path: '/hooks/applications', hmac: true },
    },
    {
      id: 'fetch_application',
      kind: 'connection.http',
      x: 260,
      y: 120,
      config: {
        method: 'GET',
        url: 'https://api.example/applications/{{trigger.id}}',
        timeout_ms: 8000,
        retries: 2,
      },
    },
    {
      id: 'screen',
      kind: 'model.agent',
      x: 520,
      y: 120,
      config: {
        model: 'claude-sonnet-4-5',
        max_iterations: 6,
        budget_tokens: 100_000,
      },
    },
    /* An agent's tools are the nodes it points at — drawn on the canvas,
       versioned in the definition, and impossible to widen at runtime. They
       used to be a list in the agent's own config, which is a second place to
       keep in step with the graph and a capability nobody would see in a
       diff. */
    {
      id: 'clause_lookup',
      kind: 'connection.http',
      x: 520,
      y: 300,
      config: {
        method: 'GET',
        url: 'https://api.example/clauses?q={{query}}',
        description: 'Look a contract clause up by text',
      },
    },
    {
      id: 'score_candidate',
      kind: 'validate.assert',
      x: 520,
      y: 396,
      config: {
        path: 'score',
        description: 'Score a candidate against the role brief',
      },
    },
    {
      id: 'gate',
      kind: 'logic.branch',
      x: 780,
      y: 120,
      config: { expression: 'score < 50' },
    },
    {
      id: 'approve',
      kind: 'approval',
      x: 1040,
      y: 24,
      config: {
        assignee: 'recruiting@northwind.example',
        question: 'Reject this candidate?',
      },
    },
    {
      id: 'notify_recruiter',
      kind: 'connection.slack',
      x: 1300,
      y: 24,
      config: { token: '{{secrets.slack_bot_token}}', channel: '#hiring-ops' },
    },
    {
      id: 'advance',
      kind: 'connection.email',
      x: 1040,
      y: 232,
      config: { to: '{{application.email}}', template: 'interview-invite' },
    },
  ],
  edges: [
    { id: 'e1', source: 'inbound', target: 'fetch_application' },
    { id: 'e2', source: 'fetch_application', target: 'screen' },
    { id: 'e3', source: 'screen', target: 'gate' },
    { id: 'e7', source: 'screen', target: 'clause_lookup' },
    { id: 'e8', source: 'screen', target: 'score_candidate' },
    { id: 'e4', source: 'gate', target: 'approve', label: 'true' },
    { id: 'e5', source: 'gate', target: 'advance', label: 'false' },
    { id: 'e6', source: 'approve', target: 'notify_recruiter' },
  ],
}

/* ------------------------------------------------------------- projects */

export const PROJECTS: Project[] = [
  {
    id: 'prj_hiring',
    slug: 'hiring',
    name: 'Hiring',
    description: 'Everything that touches a candidate record, from inbound application to offer.',
    tag: 'People',
    members: [
      { memberId: 'mem_0', role: 'owner', title: 'Head of people ops' },
      { memberId: 'mem_2', role: 'developer', title: 'Automation engineer' },
      { memberId: 'mem_4', role: 'auditor', title: 'Compliance' },
    ],
    ownerId: 'mem_0',
    workflows: ['recruiting-screen'],
    createdBy: 'd.okoye',
    createdAt: iso(120 * DAY),
    updatedBy: 'p.raman',
    updatedAt: iso(9 * DAY),
  },
  {
    id: 'prj_finance',
    slug: 'finance',
    name: 'Finance operations',
    description:
      'Ledger-adjacent automation. Every promotion into production needs a second pair of eyes.',
    tag: 'Finance',
    members: [
      { memberId: 'mem_1', role: 'admin', title: 'Tech lead' },
      { memberId: 'mem_3', role: 'developer', title: 'Developer' },
      { memberId: 'mem_5', role: 'auditor', title: 'External auditor' },
    ],
    ownerId: 'mem_1',
    workflows: ['invoice-triage', 'kyc-refresh'],
    createdBy: 'm.giron',
    createdAt: iso(96 * DAY),
    updatedBy: 'm.giron',
    updatedAt: iso(2 * DAY),
  },
  {
    id: 'prj_platform',
    slug: 'platform',
    name: 'Platform',
    description:
      'Shared workflows the other projects depend on, plus the nightly evaluation suite.',
    tag: 'Platform',
    members: [
      { memberId: 'mem_1', role: 'owner', title: 'Architect' },
      { memberId: 'mem_2', role: 'developer', title: 'Developer' },
      { memberId: 'mem_3', role: 'developer', title: 'Developer' },
    ],
    ownerId: 'mem_1',
    workflows: ['support-escalation', 'contract-review', 'model-eval-nightly'],
    createdBy: 'm.giron',
    createdAt: iso(210 * DAY),
    updatedBy: 't.lindqvist',
    updatedAt: iso(16 * HOUR),
  },
]

/* --------------------------------------------------------------- alerts */

export const ALERT_RULES: AlertRule[] = [
  {
    id: 'alr_diverge',
    name: 'Any chain divergence',
    metric: 'chain.diverged',
    threshold: 0,
    windowMinutes: 60,
    workflows: [],
    environments: [],
    channel: 'slack',
    target: '#trazium-alerts',
    enabled: true,
    createdBy: 'd.okoye',
    createdAt: iso(88 * DAY),
    lastFiredAt: iso(3 * HOUR),
    firedCount: 4,
  },
  {
    id: 'alr_fail',
    name: 'Production failures above 3/hour',
    metric: 'run.failed',
    threshold: 3,
    windowMinutes: 60,
    workflows: [],
    environments: ['prod'],
    channel: 'email',
    target: 'ops@northwind.example',
    enabled: true,
    createdBy: 'm.giron',
    createdAt: iso(61 * DAY),
    lastFiredAt: iso(19 * HOUR),
    firedCount: 12,
  },
  {
    id: 'alr_wait',
    name: 'Approval waiting over 4 hours',
    metric: 'approval.waiting',
    threshold: 240,
    windowMinutes: 240,
    workflows: ['contract-review'],
    environments: [],
    channel: 'slack',
    target: '#legal-ops',
    enabled: true,
    createdBy: 'p.raman',
    createdAt: iso(24 * DAY),
    lastFiredAt: null,
    firedCount: 0,
  },
  {
    id: 'alr_spend',
    name: 'Model spend above $200/day',
    metric: 'spend.usd',
    threshold: 200,
    windowMinutes: 1440,
    workflows: [],
    environments: [],
    channel: 'webhook',
    target: 'https://hooks.northwind.example/trazium',
    enabled: false,
    createdBy: 'd.okoye',
    createdAt: iso(9 * DAY),
    lastFiredAt: iso(6 * DAY),
    firedCount: 2,
  },
]

export const ALERT_EVENTS: AlertEvent[] = [
  {
    id: 'ale_1',
    ruleId: 'alr_diverge',
    ruleName: 'Any chain divergence',
    severity: 'critical',
    message: 'chain.walk failed: a stored event hash no longer matches its recomputed value.',
    observed: 1,
    threshold: 0,
    runId: RUNS.find((r) => r.chainOk === false)?.id ?? null,
    firedAt: iso(3 * HOUR),
    acknowledgedBy: null,
  },
  {
    id: 'ale_2',
    ruleId: 'alr_fail',
    ruleName: 'Production failures above 3/hour',
    severity: 'warning',
    message: 'Production recorded 5 failed runs in the last hour.',
    observed: 5,
    threshold: 3,
    runId: null,
    firedAt: iso(19 * HOUR),
    acknowledgedBy: null,
  },
  {
    id: 'ale_3',
    ruleId: 'alr_spend',
    ruleName: 'Model spend above $200/day',
    severity: 'info',
    message: 'Model spend reached $214.80 over the trailing day.',
    observed: 214.8,
    threshold: 200,
    runId: null,
    firedAt: iso(6 * DAY),
    acknowledgedBy: 'm.giron',
  },
]

/* ------------------------------------------------------------ schedules */

export const SCHEDULES: Schedule[] = [
  {
    id: 'sch_invoice',
    workflow: 'invoice-triage',
    workflowName: 'Invoice triage',
    env: 'prod',
    cron: '*/15 * * * *',
    timezone: 'Europe/Madrid',
    enabled: true,
    lastRunAt: iso(11 * MIN),
    nextRunAt: iso(-4 * MIN),
    createdBy: 'm.giron',
  },
  {
    id: 'sch_kyc',
    workflow: 'kyc-refresh',
    workflowName: 'KYC refresh',
    env: 'prod',
    cron: '0 2 * * *',
    timezone: 'UTC',
    enabled: true,
    lastRunAt: iso(12 * HOUR),
    nextRunAt: iso(-12 * HOUR),
    createdBy: 'd.okoye',
  },
  {
    id: 'sch_eval',
    workflow: 'model-eval-nightly',
    workflowName: 'Nightly model eval',
    env: 'dev',
    cron: '0 3 * * 1-5',
    timezone: 'UTC',
    enabled: false,
    lastRunAt: iso(3 * DAY),
    nextRunAt: iso(-13 * HOUR),
    createdBy: 'p.raman',
  },
]

/* ---------------------------------------------------------- permissions */

/* Read down a column to see what a role may do; read across a row to see who
   may do one thing. Owner is deliberately not implicit — it is listed, so the
   screen never has to special-case it. */
export const PERMISSIONS: PermissionMatrix = {
  'workflow.read': ['owner', 'admin', 'developer', 'auditor'],
  'workflow.write': ['owner', 'admin', 'developer'],
  'definition.push': ['owner', 'admin', 'developer'],
  'env.promote': ['owner', 'admin', 'developer'],
  'env.promote_protected': ['owner', 'admin'],
  'secret.write': ['owner', 'admin'],
  'run.cancel': ['owner', 'admin', 'developer'],
  'approval.decide': ['owner', 'admin', 'developer'],
  'member.manage': ['owner', 'admin'],
  'token.manage': ['owner', 'admin'],
  'project.manage': ['owner', 'admin'],
}

/* ----------------------------------------------------------- draft store

   One working copy per workflow. The starter definition seeds the workflow it
   was written for; every other slug opens on a blank graph with its trigger
   already placed, because an empty canvas gives an operator nothing to aim at. */

const DRAFTS = new Map<string, WorkflowDefinition>([
  [STARTER_DEFINITION.name, STARTER_DEFINITION],
  ['recruiting-screen', STARTER_DEFINITION],
])

const TRIGGER_KIND: Record<TriggerKind, NodeKind> = {
  webhook: 'trigger.webhook',
  cron: 'trigger.cron',
  manual: 'trigger.manual',
}

export function blankDefinition(name: string, trigger: TriggerKind): WorkflowDefinition {
  return {
    version: 1,
    name,
    nodes: [{ id: 'start', kind: TRIGGER_KIND[trigger], x: 80, y: 160, config: {} }],
    edges: [],
  }
}

export function draftFor(slug: string): WorkflowDefinition {
  const existing = DRAFTS.get(slug)
  if (existing) return existing
  const wf = WORKFLOWS.find((w) => w.slug === slug)
  const fresh = blankDefinition(wf?.name ?? slug, wf?.trigger ?? 'manual')
  DRAFTS.set(slug, fresh)
  return fresh
}

export function setDraft(slug: string, def: WorkflowDefinition): void {
  DRAFTS.set(slug, def)
}

/* ----------------------------------------------------------------- viewer */

export const VIEWER: Viewer = {
  id: MEMBERS[1].id,
  memberNumber: 'TRZ-0042',
  name: MEMBERS[1].name,
  email: MEMBERS[1].email,
  role: MEMBERS[1].role,
  orgId: ORGS[0].id,
  orgName: ORGS[0].name,
  /* No avatar on file. The monogram is not a placeholder for a missing image —
     it is what most accounts will show, so it is the designed state. */
  avatarUrl: null,
  timezone: 'Europe/Madrid',
  locale: 'en',
  joinedAt: iso(210 * DAY),
  lastActive: iso(4 * MIN),
}
