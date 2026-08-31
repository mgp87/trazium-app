import type { RunEvent } from './api/types'

/* An agent's turns, folded from the chain.

   An agent step is a loop the model drives: it thinks, reaches for a tool, is
   told what the tool answered, and thinks again. The engine writes each of
   those as ordinary events — `agent.decision` for the turn, and the tool's own
   `step.started` / `step.completed` because a tool is a node of the same
   workflow, run by the same code. Nothing here is a second record; this only
   groups events that are already in the log into the turns they belong to.

   Two sources for what the model said, and the difference matters. The
   `agent.decision` event carries a rationale truncated to 500 characters —
   deliberately, because that event is what a person skims. The whole of it is
   in the step's transcript, which is a payload. So a turn shows the full text
   when the transcript came back and the truncated one otherwise, and says
   which it is rather than quietly showing less than there was. */

export interface AgentTurn {
  iteration: number
  /** The decision event itself, so a turn can be taken back to the chain
      position it came from — and read there, like any other event. */
  decision: RunEvent
  /** What the model said on its way to deciding. */
  text: string
  /** True when the text is the event's truncated copy, not the transcript's. */
  truncated: boolean
  /** The tool it reached for, or null on the turn where it answered. */
  tool: string | null
  /** The hash of the arguments, which is what the decision event records. */
  argsHash: string | null
  /** The tool's own `step.started`, when the tool ran — this is what a reader
      clicks to see the exact arguments, fetched like any other payload. */
  toolInput: RunEvent | null
  /** The tool's `step.completed`, or its `step.failed`: a tool that failed is
      an answer the model was told about, not the end of the loop. */
  toolOutput: RunEvent | null
  toolFailed: boolean
  /** Tokens spent across every turn up to and including this one. */
  tokensSpent: number | null
  /** What this turn alone cost, from its `agent.iteration` event. */
  inputTokens: number | null
  outputTokens: number | null
  latencyMs: number | null
  /** Money, only when the definition supplied a rate — this build has no
      price catalogue, and a price without an effective date is a number that
      quietly becomes wrong. */
  cost: number | null
  /** The history was compacted before this turn, and how. Worth marking on a
      chart: a context that drops is the protection working, and a reader who
      cannot see where it happened will read the drop as lost work. */
  compacted: { strategy: string; dropped: number; summarised: boolean } | null
  /** The loop paused to take stock before this turn. */
  reflected: boolean
}

export interface AgentRun {
  node: string
  turns: AgentTurn[]
  /** What it answered, from the step's own output. Null while it is still
      going, or when the step failed before answering. */
  answer: string | null
  /** Set when the loop stopped on a bound or a tool it could not reach. */
  error: string | null
  /** Why it stopped, when it stopped because the output satisfied a schema
      rather than because the model went quiet. */
  satisfied: { by: string; output: unknown } | null
}

/**
 * The turns of one agent step, in the order the model took them.
 *
 * `events` is the whole run in seq order; `node` is the agent. A tool's events
 * name the tool's node rather than the agent's, so this walks the run rather
 * than the agent's own events — the tool call between two decisions is the
 * whole point of the view.
 */
export function agentTurns(events: RunEvent[], node: string): AgentRun | null {
  const decisions = events.filter((e) => e.node === node && e.type === 'agent.decision')
  if (decisions.length === 0) return null

  /* The step's own output holds the untruncated transcript and the answer.
     It is a payload, so it may not have travelled with the event — a turn
     falls back to the decision's copy rather than showing nothing. */
  const completed = events.find((e) => e.node === node && e.type === 'step.completed')
  const failed = events.find((e) => e.node === node && e.type === 'step.failed')
  const output = completed?.payload?.output as
    | { answer?: unknown; transcript?: unknown }
    | undefined
  const transcript = new Map<number, string>()
  if (Array.isArray(output?.transcript)) {
    for (const turn of output.transcript as Array<Record<string, unknown>>) {
      if (typeof turn.iteration === 'number' && typeof turn.text === 'string') {
        transcript.set(turn.iteration, turn.text)
      }
    }
  }

  /* The loop's own events, keyed by the iteration they belong to. They are
     emitted around the decision rather than inside it — telemetry is written
     as it happens so a run that dies still reports what it spent — so they are
     joined here rather than folded into one event at the source. */
  const iterations = new Map<number, Record<string, unknown>>()
  const compactions = new Map<number, Record<string, unknown>>()
  const reflections = new Set<number>()
  for (const event of events) {
    if (event.node !== node) continue
    const payload = event.payload ?? {}
    const at = typeof payload.iteration === 'number' ? payload.iteration : null
    if (at === null) continue
    if (event.type === 'agent.iteration') iterations.set(at, payload)
    /* Compaction happens *before* the call, so it is recorded against the
       iteration that had just finished — it belongs to the turn after it. */
    if (event.type === 'agent.context_compacted') compactions.set(at + 1, payload)
    if (event.type === 'agent.reflected') reflections.add(at + 1)
  }

  const satisfiedEvent = events.find((e) => e.node === node && e.type === 'agent.satisfied')

  const turns = decisions.map((decision, index) => {
    const payload = decision.payload ?? {}
    const iteration = typeof payload.iteration === 'number' ? payload.iteration : index + 1
    const tool = typeof payload.tool === 'string' ? payload.tool : null
    const whole = transcript.get(iteration)
    const rationale = typeof payload.rationale === 'string' ? payload.rationale : ''

    /* The tool ran between this decision and the next one. Bounded by the next
       decision rather than searched for by name: an agent that calls the same
       tool three times has three distinct calls, and matching on the name
       alone would show the first one every time. */
    const until = decisions[index + 1]?.seq ?? Number.POSITIVE_INFINITY
    const between = tool
      ? events.filter((e) => e.node === tool && e.seq > decision.seq && e.seq < until)
      : []

    const toolOutput =
      between.find((e) => e.type === 'step.completed' || e.type === 'step.failed') ?? null

    return {
      iteration,
      decision,
      text: whole ?? rationale,
      truncated: whole === undefined && rationale.length >= 500,
      tool,
      argsHash: typeof payload.args_hash === 'string' ? payload.args_hash : null,
      toolInput: between.find((e) => e.type === 'step.started') ?? null,
      toolOutput,
      toolFailed: toolOutput?.type === 'step.failed',
      tokensSpent: typeof payload.tokens_spent === 'number' ? payload.tokens_spent : null,
      ...spend(iterations.get(iteration)),
      compacted: compaction(compactions.get(iteration)),
      reflected: reflections.has(iteration),
    }
  })

  return {
    node,
    turns,
    answer: typeof output?.answer === 'string' ? output.answer : null,
    error: (failed?.payload?.error as string | undefined) ?? null,
    satisfied: satisfiedEvent
      ? {
          by: String(satisfiedEvent.payload?.by ?? ''),
          output: satisfiedEvent.payload?.output,
        }
      : null,
  }
}

const num = (v: unknown): number | null => (typeof v === 'number' ? v : null)

function spend(payload: Record<string, unknown> | undefined) {
  return {
    inputTokens: num(payload?.input_tokens),
    outputTokens: num(payload?.output_tokens),
    latencyMs: num(payload?.latency_ms),
    cost: num(payload?.cost),
  }
}

function compaction(payload: Record<string, unknown> | undefined) {
  if (!payload) return null
  return {
    strategy: String(payload.strategy ?? 'window'),
    dropped: num(payload.messages_dropped) ?? 0,
    /* A `summarise` that fell back to a window is a different run from one
       that summarised, and reading the strategy alone would not say. */
    summarised: payload.summarised === true,
  }
}
