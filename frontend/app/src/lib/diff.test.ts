/* Self-check for the version diff: `bun src/lib/diff.test.ts`.

   The thing worth guarding is the claim this makes by existing: that it names
   every way two versions can differ. A diff that misses a change is worse than
   no diff — somebody approving a deploy reads "nothing changed here" about a
   prompt that was rewritten.

   So the tests go the other way round from the usual ones. Rather than
   checking that a known change is reported, most of these make a change,
   confirm the hash moved, and then insist the diff has something to say about
   it. */

import assert from 'node:assert/strict'
import type { WorkflowDefinition } from './api/types'
import { hashDefinition } from './canon'
import { type Change, diff, summarise } from './diff'

const base: WorkflowDefinition = {
  version: 1,
  name: 'screening',
  nodes: [
    { id: 'in', kind: 'trigger.webhook', x: 0, y: 0, config: {} },
    { id: 'read', kind: 'model.llm', x: 200, y: 0, config: { prompt: 'summarise', temp: 0 } },
    { id: 'out', kind: 'connection.http', x: 400, y: 0, config: {} },
  ],
  edges: [
    { id: 'e1', source: 'in', target: 'read' },
    { id: 'e2', source: 'read', target: 'out' },
  ],
}

const clone = (): WorkflowDefinition => structuredClone(base)

assert.deepEqual(diff(base, clone()), [], 'the same definition twice is no changes')

/* Same content, different edge ids. The id is a canvas artefact and the
   connection is the same connection, so this must not read as two edges
   removed and two added. */
const relabelled = clone()
relabelled.edges = relabelled.edges.map((e, i) => ({ ...e, id: `x${i}` }))
assert.deepEqual(diff(base, relabelled), [], 'an edge is what it connects, not its id')

/* --------------------------------------------------------------- each change */

const added = clone()
added.nodes.push({ id: 'log', kind: 'connection.http', x: 400, y: 200, config: {} })
assert.deepEqual(diff(base, added), [
  { at: 'node', how: 'added', id: 'log', kind: 'connection.http' },
])

const removed = clone()
removed.nodes = removed.nodes.filter((n) => n.id !== 'out')
removed.edges = removed.edges.filter((e) => e.target !== 'out')
assert.deepEqual(diff(base, removed), [
  { at: 'node', how: 'removed', id: 'out', kind: 'connection.http' },
  { at: 'edge', how: 'removed', from: 'read', to: 'out', label: undefined },
])

const retyped = clone()
retyped.nodes[2].kind = 'connection.email'
assert.deepEqual(diff(base, retyped), [
  { at: 'node', how: 'retyped', id: 'out', from: 'connection.http', to: 'connection.email' },
])

const rewritten = clone()
rewritten.nodes[1].config.prompt = 'summarise, then score against the rubric'
assert.deepEqual(diff(base, rewritten), [
  {
    at: 'config',
    id: 'read',
    key: 'prompt',
    from: 'summarise',
    to: 'summarise, then score against the rubric',
  },
])

/* A setting that appears and one that disappears are both changes, and both
   have a side that does not exist. `null` says so; an empty string would read
   as a value somebody chose. */
const cleared = clone()
delete cleared.nodes[1].config.temp
cleared.nodes[1].config.topP = 0.9
assert.deepEqual(diff(base, cleared), [
  { at: 'config', id: 'read', key: 'temp', from: '0', to: null },
  { at: 'config', id: 'read', key: 'topP', from: null, to: '0.9' },
])

/* Position is in the definition, so moving a node is a new version. Before
   this was named, dragging one node produced a new hash and a diff that said
   it could not name the change — the most common edit in the product landing
   in the "something we do not understand" bucket. */
const moved = clone()
moved.nodes[1].y = 120
assert.notEqual(hashDefinition(moved), hashDefinition(base), 'moving a node is a new version')
assert.deepEqual(diff(base, moved), [{ at: 'node', how: 'moved', id: 'read' }])

/* A move is reported last and without coordinates. Autolayout moves every
   node at once, and a real change buried under three lines of numbers is a
   real change nobody saw. */
const relaidOut = clone()
relaidOut.nodes = relaidOut.nodes.map((n) => ({ ...n, y: (n.y ?? 0) + 60 }))
relaidOut.nodes[1].config.prompt = 'changed'
const outcome = diff(base, relaidOut)
assert.equal(outcome.filter((c) => c.at === 'node' && c.how === 'moved').length, 3)
assert.equal(
  outcome.findIndex((c) => c.at === 'config'),
  outcome.findIndex((c) => c.at === 'node' && c.how === 'moved' && c.id === 'read') - 1,
  'the settings change for a node comes before its move, not after the whole layout',
)

/* Placed and unplaced are two different statements, not two coordinates. A
   file that says where a node goes and one that leaves it to the canvas are
   different files, and calling that a "move" would describe a change in kind
   as a change in degree. */
const given = clone()
given.nodes[0].x = 40
given.nodes[0].y = 40
const bare = clone()
bare.nodes[0].x = undefined
bare.nodes[0].y = undefined
assert.notEqual(hashDefinition(bare), hashDefinition(base), 'absent is not (0, 0)')
assert.deepEqual(diff(bare, base), [{ at: 'node', how: 'placed', id: 'in' }])
assert.deepEqual(diff(base, bare), [{ at: 'node', how: 'unplaced', id: 'in' }])
assert.deepEqual(diff(base, given), [{ at: 'node', how: 'moved', id: 'in' }])

/* A branch label is part of what makes an edge that edge: re-pointing the
   "granted" arm is a removal and an addition, not silence. */
const rebranched = clone()
rebranched.edges[1] = { id: 'e2', source: 'read', target: 'out', label: 'granted' }
assert.deepEqual(diff(base, rebranched), [
  { at: 'edge', how: 'added', from: 'read', to: 'out', label: 'granted' },
  { at: 'edge', how: 'removed', from: 'read', to: 'out', label: undefined },
])

/* ------------------------------------------------- nothing changes in silence */

/* The real guarantee. Every single-field mutation that moves the hash has to
   produce at least one change — otherwise somebody is told a version is
   unchanged when it is not. */
const mutations: [string, (d: WorkflowDefinition) => void][] = [
  [
    'a node appears',
    (d) => d.nodes.push({ id: 'z', kind: 'connection.http', x: 9, y: 9, config: {} }),
  ],
  ['a node vanishes', (d) => d.nodes.splice(0, 1)],
  ['a node is retyped', (d) => (d.nodes[0].kind = 'trigger.cron')],
  ['a node is renamed', (d) => (d.nodes[2].id = 'sent')],
  ['a setting changes', (d) => (d.nodes[1].config.temp = 0.7)],
  ['a setting is added', (d) => (d.nodes[0].config.path = '/hook')],
  ['a setting is removed', (d) => delete d.nodes[1].config.prompt],
  ['a node moves', (d) => (d.nodes[0].x = 40)],
  [
    'a node loses its position',
    (d) => {
      d.nodes[0].x = undefined
      d.nodes[0].y = undefined
    },
  ],
  ['an edge appears', (d) => d.edges.push({ id: 'e3', source: 'in', target: 'out' })],
  ['an edge vanishes', (d) => d.edges.splice(0, 1)],
  ['an edge is labelled', (d) => (d.edges[0].label = 'ok')],
  ['an edge is re-pointed', (d) => (d.edges[0].target = 'out')],
]

for (const [what, mutate] of mutations) {
  const after = clone()
  mutate(after)
  assert.notEqual(hashDefinition(after), hashDefinition(base), `${what} is a new version`)
  const changes = diff(base, after)
  assert.ok(changes.length > 0, `${what} is named by the diff, not passed over in silence`)
  /* And nothing invented: every change names a node or edge that exists on one
     side or the other. */
  for (const change of changes) {
    const ids = [...base.nodes, ...after.nodes].map((n) => n.id)
    if (change.at === 'node' || change.at === 'config') {
      assert.ok(ids.includes(change.id), `${what}: ${change.id} is a node in one of the two`)
    }
  }
}

/* Renaming a node is a removal and an addition, not a rename. Nothing in the
   definition connects the old id to the new one, and guessing would be a
   guess — an id is what every event a node emits carries, so two ids are two
   nodes as far as the log is concerned. */
const renamed = clone()
renamed.nodes[2].id = 'sent'
renamed.edges[1].target = 'sent'
const both = diff(base, renamed) as Change[]
assert.ok(both.some((c) => c.at === 'node' && c.how === 'added' && c.id === 'sent'))
assert.ok(both.some((c) => c.at === 'node' && c.how === 'removed' && c.id === 'out'))

/* ---------------------------------------------------------------- summarise */

assert.equal(summarise(undefined), null, 'absent is not a value')
assert.equal(summarise(null), 'null', 'but an explicit null is')
assert.equal(summarise(''), '', 'and so is empty')
assert.equal(summarise(false), 'false', 'a falsy value is still a value')
assert.equal(summarise(0), '0')
assert.equal(summarise([1, 2, 3]), '[3 items]')
assert.equal(summarise([1]), '[1 item]')
assert.equal(summarise({ a: 1 }), '{1 key}')
assert.equal(summarise('x'.repeat(80))?.length, 60, 'a long value is cut to one line')

console.log('diff: ok')
