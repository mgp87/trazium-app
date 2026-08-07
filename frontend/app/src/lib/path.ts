import type { PathStep, Run, RunEvent, StepState, WorkflowDefinition } from './api/types'

/* The execution path is a fold, not a second record.

   Everything below comes from the run's events — the same rows the log page
   shows and the same hashes `trazium verify` walks. A step therefore carries
   the sequence numbers it folds and the chain hash it ends on, so any figure
   on the path view can be taken back to the ledger and land on the row it came
   from. Nothing here invents state a chain does not already contain. */

const NODE_EVENTS = new Set([
  'node.started',
  'node.completed',
  'http.request',
  'http.response',
  'llm.request',
  'llm.response',
  'agent.decision',
  'approval.requested',
  'approval.granted',
  'approval.denied',
  'secret.resolved',
])

export function pathFor(run: Run, events: RunEvent[]): PathStep[] {
  const order: string[] = []
  const byNode = new Map<string, RunEvent[]>()

  for (const ev of events) {
    if (!ev.node || !NODE_EVENTS.has(ev.type)) continue
    let list = byNode.get(ev.node)
    if (!list) {
      list = []
      byNode.set(ev.node, list)
      order.push(ev.node)
    }
    list.push(ev)
  }

  return order.map((node) => {
    const evs = byNode.get(node) ?? []
    const first = evs[0]
    const last = evs[evs.length - 1]
    const completed = evs.some((e) => e.type === 'node.completed')
    const waiting =
      evs.some((e) => e.type === 'approval.requested') &&
      !evs.some((e) => e.type === 'approval.granted' || e.type === 'approval.denied')

    /* A divergence is a property of a chain position, so it lands on whichever
       step happens to contain that seq — which is exactly how an auditor reads
       it: not "the run is bad" but "this step is where it stopped adding up". */
    const diverged = evs.some((e) => Boolean(e.recomputedHash))

    const state: PathStep['state'] = diverged
      ? 'diverged'
      : waiting
        ? 'waiting'
        : run.state === 'failed' && !completed
          ? 'failed'
          : completed
            ? 'ok'
            : 'running'

    const startMs = Date.parse(first.createdAt)
    const endMs = completed ? Date.parse(last.createdAt) : null

    /* Token counts live in the llm.response payload; a step with no model call
       simply has none, rather than a zero that reads as "free". */
    const tokens = evs.reduce<number | undefined>((total, e) => {
      const t = e.payload?.tokens
      return typeof t === 'number' ? (total ?? 0) + t : total
    }, undefined)

    return {
      node,
      seqs: evs.map((e) => e.seq),
      firstSeq: first.seq,
      lastSeq: last.seq,
      startedAt: first.createdAt,
      endedAt: endMs === null ? null : last.createdAt,
      durationMs: endMs === null ? null : endMs - startMs,
      eventHash: last.eventHash,
      state,
      tokens,
    }
  })
}

/**
 * Step state for every node in the definition, in definition order.
 *
 * A node the run never reached is `pending` while the run is still going and
 * `skipped` once it has stopped — the distinction matters, because a branch
 * not taken is a decision and an unreached node in a running workflow is just
 * the future. Neither is an error, and neither is drawn like one.
 */
export function stepStates(
  run: Run,
  definition: WorkflowDefinition,
  events: RunEvent[],
): StepState[] {
  const path = new Map(pathFor(run, events).map((s) => [s.node, s]))
  const live =
    run.state === 'running' || run.state === 'pending' || run.state === 'waiting_approval'

  return definition.nodes.map((node) => {
    const step = path.get(node.id)
    if (!step) {
      return {
        node: node.id,
        phase: live ? 'pending' : 'skipped',
        startedAt: null,
        endedAt: null,
        durationMs: null,
        seqs: [],
        eventHash: null,
      }
    }
    const phase =
      step.state === 'ok'
        ? 'completed'
        : step.state === 'waiting'
          ? 'waiting_approval'
          : step.state === 'running'
            ? 'running'
            : step.state === 'diverged'
              ? 'diverged'
              : 'failed'
    return {
      node: node.id,
      phase,
      startedAt: step.startedAt,
      endedAt: step.endedAt,
      durationMs: step.durationMs,
      seqs: step.seqs,
      eventHash: step.eventHash,
      tokens: step.tokens,
    }
  })
}

/**
 * Which edges the run actually traversed, and which one it is on right now.
 *
 * The ant trail is the point of the view: a reader has to see the path taken
 * without comparing timestamps. An edge counts as traversed when both ends
 * ran, and as active when a finished step feeds one that has not finished.
 */
export function edgeTrail(
  definition: WorkflowDefinition,
  steps: StepState[],
): { traversed: Set<string>; active: Set<string> } {
  const phase = new Map(steps.map((s) => [s.node, s.phase]))
  const reached = (id: string) => {
    const p = phase.get(id)
    return p !== undefined && p !== 'pending' && p !== 'skipped'
  }
  const settled = (id: string) => {
    const p = phase.get(id)
    return p === 'completed' || p === 'failed' || p === 'diverged'
  }

  const traversed = new Set<string>()
  const active = new Set<string>()
  for (const edge of definition.edges) {
    if (reached(edge.source) && reached(edge.target)) traversed.add(edge.id)
    else if (settled(edge.source) && !reached(edge.target)) active.add(edge.id)
  }
  return { traversed, active }
}
