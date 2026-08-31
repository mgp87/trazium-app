import type { DefEdge, DefNode, WorkflowDefinition } from '#/lib/api/types'

/* What changed between two versions.

   Structural, not textual. A version is the hash of its canonical form, so
   two files that differ only in key order or indentation are the same version
   and there is nothing to show — a line-by-line diff would invent changes the
   product does not believe in. This compares what the engine compares: nodes
   by id, their kind, their settings, where they sit, and the edges between
   them.

   The same comparison `trazium diff` makes in the terminal, so a reviewer
   reading a pull request and an author looking at the canvas are told the same
   story about the same two hashes. */

export type Change =
  | { at: 'node'; how: 'added' | 'removed'; id: string; kind: string }
  | { at: 'node'; how: 'retyped'; id: string; from: string; to: string }
  | { at: 'node'; how: 'moved' | 'placed' | 'unplaced'; id: string }
  | { at: 'config'; id: string; key: string; from: string | null; to: string | null }
  | { at: 'edge'; how: 'added' | 'removed'; from: string; to: string; label?: string }
  /* Different hashes and nothing above: something changed that this does not
     know how to name — the workflow's name, a field a later version added.
     Saying so beats printing nothing and implying equality. */
  | { at: 'unnamed' }

/** A value, short enough for one line. */
export function summarise(value: unknown): string | null {
  if (value === undefined) return null
  if (value === null) return 'null'
  if (typeof value === 'string') return value.length > 60 ? `${value.slice(0, 57)}...` : value
  if (typeof value === 'number' || typeof value === 'boolean') return String(value)
  if (Array.isArray(value)) return `[${value.length} item${value.length === 1 ? '' : 's'}]`
  const keys = Object.keys(value as object)
  return `{${keys.length} key${keys.length === 1 ? '' : 's'}}`
}

const byId = (def: WorkflowDefinition) => new Map(def.nodes.map((n) => [n.id, n]))

/* An edge has no identity of its own — its id is a canvas artefact and two
   files can draw the same connection with different ones. What makes an edge
   the same edge is what it connects and under which branch. */
const edgeKey = (e: DefEdge) => `${e.source} ${e.target} ${e.label ?? ''}`

function configChanges(before: DefNode, after: DefNode): Change[] {
  const keys = [...new Set([...Object.keys(before.config), ...Object.keys(after.config)])].sort()
  const out: Change[] = []
  for (const key of keys) {
    /* Compared as JSON rather than by reference, and reported by its summary:
       a diff that reprints an unchanged prompt in full is a diff nobody reads
       to the end. */
    if (JSON.stringify(before.config[key]) !== JSON.stringify(after.config[key])) {
      out.push({
        at: 'config',
        id: after.id,
        key,
        from: summarise(before.config[key]),
        to: summarise(after.config[key]),
      })
    }
  }
  return out
}

export function diff(before: WorkflowDefinition, after: WorkflowDefinition): Change[] {
  const was = byId(before)
  const now = byId(after)
  const changes: Change[] = []

  for (const id of [...now.keys()].sort()) {
    const node = now.get(id) as DefNode
    const had = was.get(id)
    if (!had) {
      changes.push({ at: 'node', how: 'added', id, kind: node.kind })
      continue
    }
    if (had.kind !== node.kind) {
      changes.push({ at: 'node', how: 'retyped', id, from: had.kind, to: node.kind })
    }
    changes.push(...configChanges(had, node))
    /* Position is part of the definition — a diagram that drifts from the one
       an auditor was shown is not evidence of anything — so moving a node is a
       new version and has to be named as one. Last, and without coordinates:
       "moved" is all anyone needs, and running autolayout would otherwise bury
       a real change under a wall of numbers.

       Placed and unplaced are not two coordinates, they are two different
       statements: one file says where this node goes and the other leaves it
       to whatever draws it. Calling either "moved" would describe a change in
       kind as a change in degree. */
    const wasPlaced = had.x !== undefined || had.y !== undefined
    const isPlaced = node.x !== undefined || node.y !== undefined
    if (wasPlaced !== isPlaced) {
      changes.push({ at: 'node', how: isPlaced ? 'placed' : 'unplaced', id })
    } else if (isPlaced && (had.x !== node.x || had.y !== node.y)) {
      changes.push({ at: 'node', how: 'moved', id })
    }
  }

  for (const id of [...was.keys()].sort()) {
    if (!now.has(id)) {
      changes.push({ at: 'node', how: 'removed', id, kind: (was.get(id) as DefNode).kind })
    }
  }

  const before_ = new Map(before.edges.map((e) => [edgeKey(e), e]))
  const after_ = new Map(after.edges.map((e) => [edgeKey(e), e]))
  for (const [key, edge] of [...after_].sort(([a], [b]) => a.localeCompare(b))) {
    if (!before_.has(key)) {
      changes.push({
        at: 'edge',
        how: 'added',
        from: edge.source,
        to: edge.target,
        label: edge.label,
      })
    }
  }
  for (const [key, edge] of [...before_].sort(([a], [b]) => a.localeCompare(b))) {
    if (!after_.has(key)) {
      changes.push({
        at: 'edge',
        how: 'removed',
        from: edge.source,
        to: edge.target,
        label: edge.label,
      })
    }
  }

  return changes
}
