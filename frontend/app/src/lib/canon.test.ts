/* Run with: bun src/lib/canon.test.ts
   No framework — the point is one runnable check that fails if the
   canonicalisation contract breaks, since a hash that moves when it shouldn't
   is invisible in the UI until someone's deploy history rewrites itself. */

import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { blake3 } from '@noble/hashes/blake3.js'
import { bytesToHex } from '@noble/hashes/utils.js'
import { defaultConfig } from '../components/flow/node-kinds'
import { STARTER_DEFINITION } from './api/fixtures'
import type { WorkflowDefinition } from './api/types'
import {
  canonicalise,
  fromYaml,
  hashDefinition,
  referencedSecrets,
  toYaml,
  validate,
} from './canon'

const base: WorkflowDefinition = {
  version: 1,
  name: 'demo',
  nodes: [{ id: 'a', kind: 'trigger.manual', x: 0, y: 0, config: { b: 1, a: 'x' } }],
  edges: [],
}

// Key order is not part of the definition.
const reordered: WorkflowDefinition = {
  ...base,
  nodes: [{ id: 'a', kind: 'trigger.manual', x: 0, y: 0, config: { a: 'x', b: 1 } }],
}
assert.equal(canonicalise(base), canonicalise(reordered), 'key order must not change canon')
assert.equal(hashDefinition(base), hashDefinition(reordered), 'key order must not change the hash')

// Number spelling is not part of the definition.
const oneDotZero: WorkflowDefinition = {
  ...base,
  nodes: [{ id: 'a', kind: 'trigger.manual', x: 0, y: 0, config: { b: 1.0, a: 'x' } }],
}
assert.equal(hashDefinition(base), hashDefinition(oneDotZero), '1 and 1.0 are the same number')

// Unicode normalisation form is not part of the definition.
const composed: WorkflowDefinition = { ...base, name: 'caf\u00e9' } // e-acute, one code point
const decomposed: WorkflowDefinition = { ...base, name: 'cafe\u0301' } // e + combining acute
assert.notEqual(composed.name, decomposed.name, 'the two spellings must really differ')
assert.equal(hashDefinition(composed), hashDefinition(decomposed), 'NFC must be applied')

// A real change must move the hash.
const changed: WorkflowDefinition = { ...base, name: 'demo2' }
assert.notEqual(hashDefinition(base), hashDefinition(changed), 'a real edit must change the hash')

// Moving a node moves the hash: position is part of the definition.
const moved: WorkflowDefinition = {
  ...base,
  nodes: [{ id: 'a', kind: 'trigger.manual', x: 40, y: 0, config: { b: 1, a: 'x' } }],
}
assert.notEqual(hashDefinition(base), hashDefinition(moved), 'position is part of the definition')

// Validation.
assert.deepEqual(validate(base, []), [], 'a single trigger with no edges is valid')

const noTrigger: WorkflowDefinition = {
  ...base,
  nodes: [{ id: 'a', kind: 'connection.http', x: 0, y: 0, config: {} }],
}
assert.equal(validate(noTrigger, [])[0].key, 'editor_err_no_trigger')

const twoTriggers: WorkflowDefinition = {
  ...base,
  nodes: [
    { id: 'a', kind: 'trigger.manual', x: 0, y: 0, config: {} },
    { id: 'b', kind: 'trigger.cron', x: 0, y: 0, config: {} },
  ],
}
assert.ok(validate(twoTriggers, []).some((p) => p.key === 'editor_err_many_triggers'))

const orphan: WorkflowDefinition = {
  ...base,
  nodes: [
    { id: 'a', kind: 'trigger.manual', x: 0, y: 0, config: {} },
    { id: 'lost', kind: 'connection.http', x: 0, y: 0, config: {} },
  ],
}
assert.deepEqual(
  validate(orphan, []).map((p) => [p.key, p.nodeId]),
  [['editor_err_orphan', 'lost']],
)

// Secret references are found and checked against what exists.
const withSecret: WorkflowDefinition = {
  ...base,
  nodes: [
    { id: 'a', kind: 'trigger.manual', x: 0, y: 0, config: {} },
    {
      id: 's',
      kind: 'connection.slack',
      x: 0,
      y: 0,
      config: { token: '{{secrets.slack_bot_token}}' },
    },
  ],
  edges: [{ id: 'e', source: 'a', target: 's' }],
}
assert.deepEqual(referencedSecrets(withSecret.nodes[1]), ['slack_bot_token'])
assert.ok(validate(withSecret, []).some((p) => p.key === 'editor_err_missing_secret'))
assert.deepEqual(validate(withSecret, ['slack_bot_token']), [])

// The starter definition the editor opens with must itself be valid and render.
const knownSecrets = ['slack_bot_token', 'anthropic_api_key']
assert.deepEqual(validate(STARTER_DEFINITION, knownSecrets), [], 'starter definition must be valid')

const yaml = toYaml(STARTER_DEFINITION)
assert.match(yaml, /^version: 1$/m)
assert.match(yaml, /^ {2}- id: inbound$/m)
assert.match(yaml, /channel: "#hiring-ops"/, 'strings needing quotes must be quoted')
/* Block sequences, checked against a definition built here rather than the
   starter one: an agent's tools are the nodes it points at now, so the starter
   has no list left to assert on — and a serialiser test that depends on
   fixture content breaks whenever the fixture changes for unrelated reasons. */
assert.match(
  toYaml({
    ...base,
    nodes: [
      { id: 'a', kind: 'trigger.manual', x: 0, y: 0, config: {} },
      { id: 'n', kind: 'connection.slack', x: 0, y: 0, config: { channels: ['#ops', '#hiring'] } },
    ],
    edges: [{ id: 'e', source: 'a', target: 'n' }],
  }),
  /^ {8}- "#ops"$/m,
  'arrays render as block sequences',
)
assert.ok(!yaml.includes('undefined'), 'no undefined leaks into the YAML')

// A secret referenced from inside a list field must still be found: several
// node kinds put them there, and emitPair serialises lists into the YAML.
const secretInList: WorkflowDefinition = {
  ...base,
  nodes: [
    { id: 'a', kind: 'trigger.manual', x: 0, y: 0, config: {} },
    {
      id: 'agent',
      kind: 'model.agent',
      x: 0,
      y: 0,
      config: { tools: ['lookup', '{{secrets.tool_key}}'] },
    },
  ],
  edges: [{ id: 'e', source: 'a', target: 'agent' }],
}
assert.deepEqual(referencedSecrets(secretInList.nodes[1]), ['tool_key'])
assert.ok(validate(secretInList, []).some((p) => p.key === 'editor_err_missing_secret'))
assert.deepEqual(validate(secretInList, ['tool_key']), [])

// Two triggers must report the duplicate, and must not additionally report
// everything downstream of the second one as unreachable.
const twoTriggersWithWork: WorkflowDefinition = {
  ...base,
  nodes: [
    { id: 't1', kind: 'trigger.manual', x: 0, y: 0, config: {} },
    { id: 't2', kind: 'trigger.cron', x: 0, y: 0, config: {} },
    { id: 'work', kind: 'connection.http', x: 0, y: 0, config: {} },
  ],
  edges: [{ id: 'e', source: 't2', target: 'work' }],
}
const twoTriggerProblems = validate(twoTriggersWithWork, [])
assert.ok(twoTriggerProblems.some((p) => p.key === 'editor_err_many_triggers'))
assert.ok(
  !twoTriggerProblems.some((p) => p.key === 'editor_err_orphan'),
  'reachability must seed from every trigger, not just the first',
)

// YAML 1.1 reads more words as booleans than 1.2 does; those must be quoted.
const reserved: WorkflowDefinition = {
  ...base,
  nodes: [
    {
      id: 'a',
      kind: 'trigger.manual',
      x: 0,
      y: 0,
      config: { a: 'on', b: 'No', c: 'YES', d: '~', e: 'off' },
    },
  ],
}
const reservedYaml = toYaml(reserved)
for (const word of ['"on"', '"No"', '"YES"', '"~"', '"off"']) {
  assert.ok(reservedYaml.includes(word), `${word} must be quoted in YAML`)
}

// Adding a node must not seed placeholder text as if the user had typed it.
const webhookConfig = defaultConfig('trigger.webhook')
assert.equal(webhookConfig.path, '', 'placeholders are hints, not values')
assert.equal(defaultConfig('connection.http').url, '')
assert.equal(defaultConfig('connection.http').timeout_ms, 8000, 'real defaults survive')

/* A definition that survives a trip through the file a user commits is the
   whole point of the import.

   Two caveats the assertions below encode rather than hide. Edge ids are
   derived from the endpoints instead of being written to the file, so the
   invariant only holds for graphs the editor produced — the starter fixture
   still carries hand-written ids from before that rule. And toYaml sorts nodes
   and edges by id while canonicalise is order-sensitive, so the hash matches
   only once both sides are in the same order; sorting is compared here rather
   than in canonicalise, which the Rust core's golden vectors pin. */
const bySortedId = (def: WorkflowDefinition): WorkflowDefinition => ({
  ...def,
  nodes: [...def.nodes].sort((a, b) => a.id.localeCompare(b.id)),
  edges: [...def.edges].sort((a, b) => a.id.localeCompare(b.id)),
})

const exported: WorkflowDefinition = {
  ...STARTER_DEFINITION,
  edges: STARTER_DEFINITION.edges.map((e) => ({
    ...e,
    id: `e_${e.source}__${e.target}__${e.label ?? 'out'}`,
  })),
}
const reread = fromYaml(toYaml(exported))

assert.equal(
  hashDefinition(bySortedId(reread)),
  hashDefinition(bySortedId(exported)),
  'YAML round-trip must not change the definition',
)
assert.equal(reread.nodes.length, exported.nodes.length)
assert.equal(reread.edges.length, exported.edges.length)
/* A list in a node's config survives the round trip. Built here rather than
   read off the starter definition, which no longer has one: an agent's tools
   are the edges it draws. */
const withList = fromYaml(
  toYaml({
    ...base,
    nodes: [
      { id: 'a', kind: 'trigger.manual', x: 0, y: 0, config: {} },
      { id: 'n', kind: 'connection.slack', x: 0, y: 0, config: { channels: ['#ops', '#hiring'] } },
    ],
    edges: [{ id: 'e_a__n__out', source: 'a', target: 'n' }],
  }),
)
assert.deepEqual(
  withList.nodes.find((n) => n.id === 'n')?.config.channels,
  ['#ops', '#hiring'],
  'list config survives the round trip',
)
assert.equal(
  reread.nodes.find((n) => n.id === 'inbound')?.config.hmac,
  true,
  'booleans come back as booleans, not as the string "true"',
)

// A file this parser cannot read is rejected, never half-applied.
assert.throws(() => fromYaml('version: 1\nname: x\nnodes:\n  - id: a\n'), /id and a type/)
assert.throws(() => fromYaml('version: 1\nname: x\nnodes:\n  - id: a\n'), /id and a type/)
assert.throws(() => fromYaml('surprise: 1\n'), /unknown top-level key/)

/* The golden vectors, shared with the Rust core (packages/canon-vectors.json).
   The core is the authority and fills the expected values; this side must
   reproduce them byte for byte, because the editor shows a hash for a
   definition the API has not seen yet. Canonical form and hash are both
   compared: same bytes, same BLAKE3, or the editor is lying about what a push
   will store. */
const vectorsPath = new URL('../../../../packages/canon-vectors.json', import.meta.url)
const { vectors } = JSON.parse(readFileSync(vectorsPath, 'utf8')) as {
  vectors: Array<{ name: string; input: unknown; canon: string; blake3: string }>
}
assert.ok(vectors.length > 0, 'an empty corpus proves nothing')
for (const v of vectors) {
  assert.equal(canonicalise(v.input), v.canon, `canonical form drifted: ${v.name}`)
  assert.equal(
    bytesToHex(blake3(new TextEncoder().encode(v.canon))),
    v.blake3,
    `hash drifted: ${v.name}`,
  )
}

/* The definition vectors: the same definitions the Rust core parses from YAML
   (backend/crates/core/tests/definitions.rs). The canvas object hashes here,
   the committed file hashes there, and both must land on the pinned value —
   otherwise a push from the editor and a push of the identical file by curl
   would be two versions of the same thing. */
const defVectorsPath = new URL('../../../../packages/definition-vectors.json', import.meta.url)
const defVectors = JSON.parse(readFileSync(defVectorsPath, 'utf8')) as {
  vectors: Array<{ name: string; editor: WorkflowDefinition; hash: string; yaml: string }>
}
assert.ok(defVectors.vectors.length > 0, 'an empty corpus proves nothing')
for (const v of defVectors.vectors) {
  assert.equal(hashDefinition(v.editor), v.hash, `definition hash drifted: ${v.name}`)
  // The YAML in the file is the YAML this editor writes for that definition.
  assert.equal(toYaml(v.editor), v.yaml, `the emitted file drifted: ${v.name}`)
  // And reading it back gives a definition that hashes the same.
  assert.equal(hashDefinition(fromYaml(v.yaml)), v.hash, `round trip drifted: ${v.name}`)
}

console.log('canon: ok')
