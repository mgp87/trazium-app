/* Self-check for the agent fold: `bun src/lib/agent.test.ts`.
   A turn that shows the wrong tool call, or an answer attributed to the wrong
   iteration, is worse than no view at all — somebody would act on it. */

import assert from 'node:assert/strict'
import { agentTurns } from './agent'
import type { RunEvent } from './api/types'

let seq = 0
function ev(type: string, node: string | null, payload: Record<string, unknown> = {}): RunEvent {
  seq += 1
  return {
    seq,
    runId: 'run',
    type: type as RunEvent['type'],
    actor: 'runtime',
    node,
    payloadHash: 'a'.repeat(64),
    prevHash: 'b'.repeat(64),
    eventHash: 'c'.repeat(64),
    createdAt: new Date(1_770_000_000_000 + seq * 1000).toISOString(),
    payloadBytes: 128,
    payload,
  }
}

/* An agent that looks a candidate up twice — the same tool, different
   arguments — and then answers. Five turns, which is the DoD's number. */
const events: RunEvent[] = [
  ev('run.started', null, {}),
  ev('step.started', 'screen', { type: 'model.agent' }),
  ev('agent.decision', 'screen', {
    iteration: 1,
    tool: 'lookup',
    args_hash: 'd'.repeat(64),
    rationale: 'I should look her up first.',
    tokens_spent: 120,
  }),
  ev('step.started', 'lookup', { type: 'logic.merge', input: { name: 'Ada' } }),
  ev('step.completed', 'lookup', { type: 'logic.merge', output: { years: 11 } }),
  ev('agent.decision', 'screen', {
    iteration: 2,
    tool: 'lookup',
    args_hash: 'e'.repeat(64),
    rationale: 'Once more, for the other role.',
    tokens_spent: 260,
  }),
  ev('step.started', 'lookup', { type: 'logic.merge', input: { name: 'Grace' } }),
  ev('step.completed', 'lookup', { type: 'logic.merge', output: { years: 4 } }),
  ev('agent.decision', 'screen', {
    iteration: 3,
    tool: 'score',
    args_hash: 'f'.repeat(64),
    rationale: 'Now I can score.',
    tokens_spent: 410,
  }),
  ev('step.started', 'score', { type: 'validate.assert' }),
  ev('step.failed', 'score', { type: 'validate.assert', error: 'ok was false' }),
  ev('agent.decision', 'screen', {
    iteration: 4,
    tool: null,
    args_hash: '0'.repeat(64),
    rationale: 'x'.repeat(500),
    tokens_spent: 610,
  }),
  ev('step.completed', 'screen', {
    type: 'model.agent',
    output: {
      answer: 'She scores 91.',
      iterations: 4,
      transcript: [
        { iteration: 1, text: 'I should look her up first.' },
        { iteration: 2, text: 'Once more, for the other role.' },
        { iteration: 3, text: 'Now I can score.' },
        // The whole of what the decision event truncated.
        { iteration: 4, text: `${'x'.repeat(500)} and the rest of the sentence.` },
      ],
    },
  }),
]

const agent = agentTurns(events, 'screen')
assert.ok(agent, 'an agent step folds into turns')
assert.equal(agent.turns.length, 4, 'one turn per decision')
assert.equal(agent.answer, 'She scores 91.')
assert.equal(agent.error, null)

/* The same tool called twice gets two distinct calls. Matching on the name
   alone would show the first one on every turn — the bug this guards. */
const [first, second] = agent.turns
assert.equal(first.tool, 'lookup')
assert.equal(second.tool, 'lookup')
assert.deepEqual(first.toolInput?.payload?.input, { name: 'Ada' })
assert.deepEqual(second.toolInput?.payload?.input, { name: 'Grace' })
assert.deepEqual(first.toolOutput?.payload?.output, { years: 11 })
assert.deepEqual(second.toolOutput?.payload?.output, { years: 4 })
assert.ok(first.decision.seq < second.decision.seq)

/* A tool that failed is an answer, not the end: the model was told and kept
   going, and the view has to say so rather than drawing a dead run. */
const third = agent.turns[2]
assert.equal(third.toolFailed, true)
assert.equal(third.toolOutput?.payload?.error, 'ok was false')
assert.equal(agent.turns[3].tool, null, 'the last turn answered rather than reaching')

/* The transcript wins over the event's truncated copy, and a turn says which
   one it is showing rather than quietly showing less than there was. */
assert.ok(
  agent.turns[3].text.endsWith('and the rest of the sentence.'),
  'the whole of what the model said, from the transcript',
)
assert.equal(agent.turns[3].truncated, false)

const withoutTranscript = agentTurns(
  events.filter((e) => !(e.node === 'screen' && e.type === 'step.completed')),
  'screen',
)
assert.ok(withoutTranscript)
assert.equal(withoutTranscript.answer, null, 'no answer while the step has not completed')
assert.equal(
  withoutTranscript.turns[3].truncated,
  true,
  'a payload that did not travel leaves the truncated copy, and says so',
)
assert.equal(withoutTranscript.turns[0].truncated, false, 'a short rationale is whole')

// A step that is not an agent has no turns rather than an empty view.
assert.equal(agentTurns(events, 'lookup'), null)

/* A loop stopped by its own bound: the turns it did take are still there,
   because an agent that hit its budget has done work somebody needs to see. */
const bounded = agentTurns(
  [
    ...events.slice(0, 5),
    ev('step.failed', 'screen', {
      type: 'model.agent',
      error: 'this agent reached 3 iterations; the limit is 3 — 3 turns recorded',
    }),
  ],
  'screen',
)
assert.ok(bounded)
assert.equal(bounded.turns.length, 1)
assert.ok(bounded.error?.includes('the limit is 3'))
assert.equal(bounded.answer, null)

/* ------------------------------------------------------ the loop's own events

   Telemetry, compaction and the reason a loop stopped are written around the
   decision rather than inside it — a run that dies mid-turn still has to
   report what it spent — so the fold has to join them back. Getting the
   off-by-one wrong here would put the compaction mark on the wrong bar, which
   is worse than not drawing it: it would say work was dropped at a turn where
   it was not. */

seq = 0
const loop: RunEvent[] = [
  ev('run.started', null, {}),
  ev('agent.iteration', 'screen', {
    iteration: 1,
    input_tokens: 800,
    output_tokens: 20,
    latency_ms: 410,
  }),
  ev('agent.decision', 'screen', { iteration: 1, tool: 'lookup', tokens_spent: 820 }),
  // Compaction happens before the call, so it is recorded against the turn
  // that had just finished — and belongs to the one after it.
  ev('agent.context_compacted', 'screen', {
    iteration: 1,
    strategy: 'window',
    messages_dropped: 6,
    summarised: false,
  }),
  ev('agent.reflected', 'screen', { iteration: 1, every: 1 }),
  ev('agent.iteration', 'screen', {
    iteration: 2,
    input_tokens: 300,
    output_tokens: 15,
    latency_ms: 220,
    cost: 0.0012,
  }),
  ev('agent.decision', 'screen', { iteration: 2, tool: null, tokens_spent: 1135 }),
  ev('agent.satisfied', 'screen', { iteration: 2, by: 'answer', output: { decision: 'advance' } }),
  ev('step.completed', 'screen', { type: 'model.agent', output: { answer: 'done' } }),
]

const folded = agentTurns(loop, 'screen')
assert.ok(folded)
assert.equal(folded.turns.length, 2)

assert.equal(folded.turns[0].inputTokens, 800)
assert.equal(folded.turns[0].latencyMs, 410)
assert.equal(folded.turns[0].cost, null, 'no rate given, so no cost invented')
assert.equal(folded.turns[1].cost, 0.0012)

assert.equal(folded.turns[0].compacted, null, 'the turn before the compaction is untouched')
assert.deepEqual(
  folded.turns[1].compacted,
  { strategy: 'window', dropped: 6, summarised: false },
  'the mark lands on the first turn that was actually smaller',
)
assert.equal(folded.turns[0].reflected, false)
assert.equal(folded.turns[1].reflected, true)

/* A `summarise` that fell back to a window is a different run from one that
   summarised, and reading the strategy alone would not say so. */
assert.equal(folded.turns[1].compacted?.summarised, false)

assert.deepEqual(folded.satisfied, { by: 'answer', output: { decision: 'advance' } })
assert.equal(agentTurns(events, 'screen')?.satisfied, null, 'and null when nothing claimed it')

console.log('agent: ok')
