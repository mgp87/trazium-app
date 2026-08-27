/* Self-check for the trace fold: `bun src/lib/path.test.ts`.
   The trail decides what a reader believes about which way a run went, so it
   is the part that has to be right. */

import assert from 'node:assert/strict'
import { eventsFor, RUNS, STARTER_DEFINITION } from './api/fixtures'
import { edgeTrail, pathFor, stepStates } from './path'

/** Assert-and-narrow: a missing fixture is a test failure, not a crash. */
function must<T>(value: T | undefined, what: string): T {
  assert.ok(value !== undefined, what)
  return value
}

const run = must(
  RUNS.find((r) => r.state === 'completed'),
  'fixtures include a completed run',
)
const events = eventsFor(run)

/* Every step folds real chain positions, in order, and ends on the hash of its
   last event — that is what makes a figure on the trace checkable. */
const path = pathFor(run, events)
assert.ok(path.length > 0, 'a completed run has steps')
for (const step of path) {
  assert.ok(step.seqs.length > 0, `${step.node} folds at least one event`)
  assert.equal(step.firstSeq, step.seqs[0])
  assert.equal(step.lastSeq, step.seqs[step.seqs.length - 1])
  const last = must(
    events.find((e) => e.seq === step.lastSeq),
    `${step.node} lastSeq exists in the log`,
  )
  assert.equal(step.eventHash, last.eventHash, `${step.node} ends on its last event's hash`)
}

/* One state per node in the definition, and never one for a node outside it. */
const steps = stepStates(run, STARTER_DEFINITION, events)
assert.equal(steps.length, STARTER_DEFINITION.nodes.length)
assert.deepEqual(steps.map((s) => s.node).sort(), STARTER_DEFINITION.nodes.map((n) => n.id).sort())

/* A finished run has no pending steps — an unreached node is a branch not
   taken, which is a different statement and drawn differently. */
assert.ok(!steps.some((s) => s.phase === 'pending'), 'a finished run has nothing pending')

/* The trail never marks an edge both taken and in progress, and never marks an
   edge into a node that was never reached as traversed. */
const trail = edgeTrail(STARTER_DEFINITION, steps)
for (const id of trail.active) assert.ok(!trail.traversed.has(id), `${id} is not both`)
const phase = new Map(steps.map((s) => [s.node, s.phase]))
for (const id of trail.traversed) {
  const edge = must(
    STARTER_DEFINITION.edges.find((e) => e.id === id),
    `${id} is an edge of the definition`,
  )
  for (const end of [edge.source, edge.target]) {
    assert.ok(
      phase.get(end) !== 'skipped' && phase.get(end) !== 'pending',
      `${id} traversed implies ${end} ran`,
    )
  }
}

/* A running run keeps a frontier: something is unreached, and the edge into it
   is what marches. */
const liveRun = must(
  RUNS.find((r) => r.state === 'running'),
  'fixtures include a running run',
)
const liveSteps = stepStates(liveRun, STARTER_DEFINITION, eventsFor(liveRun))
assert.ok(
  liveSteps.some((s) => s.phase === 'pending'),
  'a live run has pending steps',
)

/* The fold speaks the engine's vocabulary, not a frontend one. A step that
   completed reads completed — the bug this guards against renders every
   finished step as still running, and it shipped once. */
const folded = must(
  path.find((s) => s.state === 'ok'),
  'a completed run has a step that reads ok',
)
assert.ok(folded.durationMs !== null, 'a finished step has a duration')

const failedRun = must(
  RUNS.find((r) => r.state === 'failed'),
  'fixtures include a failed run',
)
const failedPath = pathFor(failedRun, eventsFor(failedRun))
const broke = must(
  failedPath.find((s) => s.state === 'failed'),
  'a failed run names the step that broke',
)
assert.ok(
  broke.durationMs !== null,
  'a step that failed still ended — how long it took before breaking is the first question asked',
)
assert.ok(
  failedPath.filter((s) => s.state === 'failed').length < failedPath.length,
  'a later step did not fail merely by being in a failed run',
)

/* Tokens come from llm.called, split the way a provider bills them, and a step
   that called no model has none rather than a zero that reads as free. */
const billed = must(
  path.find((s) => s.tokens !== undefined),
  'a run with a model call folds its tokens',
)
assert.ok(billed.tokens && billed.tokens > 0)
assert.ok(
  path.some((s) => s.tokens === undefined),
  'a step with no model call has no token count at all',
)

console.log('path: ok')
