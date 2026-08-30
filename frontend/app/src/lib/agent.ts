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
}

export interface AgentRun {
  node: string
  turns: AgentTurn[]
  /** What it answered, from the step's own output. Null while it is still
      going, or when the step failed before answering. */
  answer: string | null
  /** Set when the loop stopped on a bound or a tool it could not reach. */
  error: string | null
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
    }
  })

  return {
    node,
    turns,
    answer: typeof output?.answer === 'string' ? output.answer : null,
    error: (failed?.payload?.error as string | undefined) ?? null,
  }
}
