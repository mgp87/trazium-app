/* Run with: bun src/lib/schema.test.ts
   Guards the seam: fixtures must satisfy the schemas, and the structural
   rules must reject what the API would reject. */

import assert from 'node:assert/strict'
import { RUNS, STARTER_DEFINITION } from './api/fixtures'
import { newSecretSchema, parseResponse, runSchema, workflowDefinitionSchema } from './schema'

// The fixtures must satisfy the schemas, or the two have drifted.
const def = workflowDefinitionSchema.safeParse(STARTER_DEFINITION)
assert.ok(
  def.success,
  `starter definition must parse: ${JSON.stringify(def.error?.issues?.slice(0, 3))}`,
)

for (const run of RUNS) {
  const r = runSchema.safeParse(run)
  assert.ok(r.success, `run ${run.id} must parse: ${JSON.stringify(r.error?.issues?.slice(0, 2))}`)
}

// Structural rules the shape alone cannot express.
const dupIds = workflowDefinitionSchema.safeParse({
  ...STARTER_DEFINITION,
  nodes: [STARTER_DEFINITION.nodes[0], STARTER_DEFINITION.nodes[0]],
  edges: [],
})
assert.ok(!dupIds.success, 'duplicate node ids must be rejected')

const danglingEdge = workflowDefinitionSchema.safeParse({
  ...STARTER_DEFINITION,
  edges: [{ id: 'x', source: 'nope', target: 'inbound' }],
})
assert.ok(!danglingEdge.success, 'an edge from an unknown node must be rejected')

assert.ok(!newSecretSchema.safeParse({ name: 'Bad-Name', value: 'x' }).success)
assert.ok(newSecretSchema.safeParse({ name: 'slack_bot_token', value: 'x' }).success)

try {
  parseResponse('GET /v1/runs', runSchema, { nope: true })
  assert.fail('parseResponse must throw on a bad shape')
} catch (e) {
  assert.match(String(e), /unexpected shape/)
}

console.log('schema: ok')
