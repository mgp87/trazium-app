/* Self-check for the layout: `bun src/lib/layout.test.ts`.

   A layout is judged by eye, which is exactly why the parts that can be
   checked mechanically should be: an edge that points backwards, two nodes in
   the same place, or a tab that hangs on a graph somebody is still typing. */

import assert from 'node:assert/strict'
import type { WorkflowDefinition } from './api/types'
import { layout, type PlacedDefinition, place, unplaced } from './layout'

const base: Omit<WorkflowDefinition, 'nodes' | 'edges'> = {
  version: 1,
  name: 'test',
}

/* Nodes arrive without positions by default, which is what a hand-written
   file looks like. Pass `at` to place them the way a canvas would have. */
function def(
  nodes: string[],
  edges: [string, string][],
  where: (id: string) => { x?: number; y?: number } = () => ({}),
): WorkflowDefinition {
  return {
    ...base,
    nodes: nodes.map((id) => ({
      id,
      kind: id === nodes[0] ? 'trigger.manual' : 'logic.merge',
      ...where(id),
      config: {},
    })),
    edges: edges.map(([source, target]) => ({ id: `${source}-${target}`, source, target })),
  }
}

const at = (d: PlacedDefinition, id: string) => {
  const node = d.nodes.find((n) => n.id === id)
  assert.ok(node, `${id} is in the definition`)
  return node
}

/* A chain runs left to right, one column each. */
const chain = layout(
  def(
    ['a', 'b', 'c', 'd'],
    [
      ['a', 'b'],
      ['b', 'c'],
      ['c', 'd'],
    ],
  ),
)
assert.equal(at(chain, 'a').x, 0)
assert.ok(at(chain, 'b').x > at(chain, 'a').x, 'each step is right of the one before')
assert.ok(at(chain, 'c').x > at(chain, 'b').x)
assert.ok(at(chain, 'd').x > at(chain, 'c').x)
assert.equal(
  new Set(chain.nodes.map((n) => n.y)).size,
  1,
  'and a chain with no branches is one row',
)

/* A branch splits and rejoins. The join sits right of both sides — longest
   path, not shortest, so no edge ever points backwards. */
const diamond = layout(
  def(
    ['start', 'left', 'right', 'end'],
    [
      ['start', 'left'],
      ['start', 'right'],
      ['left', 'end'],
      ['right', 'end'],
    ],
  ),
)
assert.equal(at(diamond, 'left').x, at(diamond, 'right').x, 'the two sides share a column')
assert.notEqual(at(diamond, 'left').y, at(diamond, 'right').y, 'and not a row')
assert.ok(at(diamond, 'end').x > at(diamond, 'left').x, 'the join is right of both sides')

/* An unbalanced join: one side takes three steps, the other one. The join
   still sits right of the longest, which is what stops an edge from pointing
   backwards across the canvas. */
const uneven = layout(
  def(
    ['start', 'one', 'two', 'three', 'shortcut', 'end'],
    [
      ['start', 'one'],
      ['one', 'two'],
      ['two', 'three'],
      ['three', 'end'],
      ['start', 'shortcut'],
      ['shortcut', 'end'],
    ],
  ),
)
assert.ok(at(uneven, 'end').x > at(uneven, 'three').x)
assert.ok(at(uneven, 'end').x > at(uneven, 'shortcut').x)

/* Every node has its own place. Two nodes at the same coordinates is the bug
   this whole function exists to fix, so it is worth asserting rather than
   assuming. */
const wide = layout(
  def(
    ['t', 'a', 'b', 'c', 'd', 'e'],
    [
      ['t', 'a'],
      ['t', 'b'],
      ['t', 'c'],
      ['t', 'd'],
      ['t', 'e'],
    ],
  ),
)
const places = wide.nodes.map((n) => `${n.x},${n.y}`)
assert.equal(new Set(places).size, places.length, `two nodes share a place: ${places}`)

/* A cycle is not a valid definition and is refused elsewhere — but this runs
   on text somebody is still typing, and a layout that hangs the tab is a worse
   answer than one that is slightly wrong. */
const cyclic = layout(
  def(
    ['a', 'b', 'c'],
    [
      ['a', 'b'],
      ['b', 'c'],
      ['c', 'a'],
    ],
  ),
)
assert.equal(cyclic.nodes.length, 3, 'it returns rather than spinning')

/* An edge naming a node that is not there is ignored rather than fatal: half a
   paste, or a file mid-edit. */
const dangling = layout(
  def(
    ['a', 'b'],
    [
      ['a', 'b'],
      ['b', 'ghost'],
    ],
  ),
)
assert.equal(dangling.nodes.length, 2)

/* Nothing to lay out is not an error. */
assert.deepEqual(layout({ ...base, nodes: [], edges: [] }).nodes, [])

/* And the question the editor asks before touching anything. Laying out a
   graph somebody arranged by hand is vandalism, not help. */
assert.equal(
  unplaced(def(['a', 'b'], [['a', 'b']])),
  true,
  'a file that never said where anything goes',
)

/* The reason position became optional rather than defaulting to the origin.
   This used to read as "nobody placed these", so the editor would rearrange a
   diagram somebody had deliberately stacked — and there was no way to tell the
   two apart, because both were (0, 0). */
const stacked = def(['a', 'b'], [['a', 'b']], () => ({ x: 0, y: 0 }))
assert.equal(unplaced(stacked), false, 'the origin is a place somebody can choose')
assert.deepEqual(place(stacked), stacked, 'and a chosen arrangement is left alone')

assert.equal(
  unplaced(def(['a', 'b'], [['a', 'b']], (id) => (id === 'a' ? { x: 0, y: 0 } : {}))),
  true,
  'half-placed is placed by nobody: a layout is an arrangement, not a per-node opinion',
)

/* `place` is the whole point: what a canvas draws, without touching what gets
   hashed. */
const written = def(
  ['t', 'x', 'y'],
  [
    ['t', 'x'],
    ['t', 'y'],
  ],
)
const drawn = place(written)
assert.ok(
  drawn.nodes.every((n) => typeof n.x === 'number' && typeof n.y === 'number'),
  'everything ends up somewhere',
)
assert.ok(
  written.nodes.every((n) => n.x === undefined),
  "and the definition it came from is untouched — persisting this would replace \
the author's file with a picture of it",
)
assert.notEqual(
  new Set(drawn.nodes.map((n) => `${n.x},${n.y}`)).size,
  1,
  'three nodes are not one pile',
)

console.log('layout: ok')
