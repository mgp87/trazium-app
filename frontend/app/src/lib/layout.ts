import type { DefNode, WorkflowDefinition } from './api/types'

/* Putting a graph where somebody can read it.

   A workflow arrives without positions more often than you would think: an
   import, a paste, a definition somebody wrote by hand, and — soon — one a
   model wrote. Position is optional in the definition for exactly that reason:
   somebody writing YAML is describing a workflow, not a drawing, and making
   them supply pixel coordinates before their file will run is making them do
   the canvas's job.

   So the canvas does it. `place()` fills the gaps for drawing and nothing
   writes the result back — a definition on the server that differs from the
   file in the repository would break the only promise the hash makes.

   The layout is layered, because these graphs are: a trigger, then what
   follows it, then what follows that. Three passes.

   **Depth** — each node sits one layer right of the furthest thing that
   reaches it. Longest path rather than shortest, so an edge never points
   backwards and a reader's eye never has to.

   **Order** — within a layer, a node sits at the average height of what feeds
   it. That is the barycentre heuristic, it is two lines, and it removes most
   crossings; the ones it leaves are the ones a person would draw anyway.

   **Coordinates** — fixed columns, and rows centred per layer so a wide layer
   does not shove a narrow one to the top.

   Deliberately not a graph library. This is sixty lines against a graph of
   twenty nodes; a dependency would be four hundred kilobytes to do the same
   arithmetic differently. */

/** Enough room for the widest node and a legible gap. */
const COLUMN = 260
const ROW = 120

/** A node that is definitely somewhere. */
export type PlacedNode = DefNode & { x: number; y: number }

/** A definition with every node somewhere. What a canvas can draw. */
export type PlacedDefinition = Omit<WorkflowDefinition, 'nodes'> & { nodes: PlacedNode[] }

export function layout(def: WorkflowDefinition): PlacedDefinition {
  if (def.nodes.length === 0) return def as PlacedDefinition

  const byId = new Map(def.nodes.map((n) => [n.id, n]))
  /* Only the parents. Depth is measured from what reaches a node, and the
     barycentre is the average of the same set — nothing here ever asks what a
     node points at. */
  const incoming = new Map<string, string[]>()
  for (const edge of def.edges) {
    if (!byId.has(edge.source) || !byId.has(edge.target)) continue
    incoming.set(edge.target, [...(incoming.get(edge.target) ?? []), edge.source])
  }

  /* ---------------------------------------------------------- depth */

  const depth = new Map<string, number>()
  const visiting = new Set<string>()

  /* Longest path from anything with no parent. Memoised, and guarded against a
     cycle: a definition with one is invalid and refused elsewhere, but this
     runs on text somebody is still typing, and a layout that hangs the tab is
     a worse answer than a layout that is slightly wrong. */
  const depthOf = (id: string): number => {
    const known = depth.get(id)
    if (known !== undefined) return known
    if (visiting.has(id)) return 0
    visiting.add(id)

    const parents = incoming.get(id) ?? []
    const value = parents.length === 0 ? 0 : Math.max(...parents.map((p) => depthOf(p) + 1))

    visiting.delete(id)
    depth.set(id, value)
    return value
  }
  for (const node of def.nodes) depthOf(node.id)

  /* ---------------------------------------------------------- order */

  const layers: string[][] = []
  for (const node of def.nodes) {
    const at = depth.get(node.id) ?? 0
    layers[at] ??= []
    layers[at].push(node.id)
  }

  const row = new Map<string, number>()
  layers.forEach((layer, index) => {
    if (index === 0) {
      /* The first layer keeps the order the file gave it, which is the order
         somebody wrote and therefore the order they expect. */
      layer.forEach((id, n) => {
        row.set(id, n)
      })
      return
    }

    /* Everything else sits at the average height of what feeds it. Nodes with
       no placed parent keep their position in the layer rather than piling at
       the top. */
    const barycentre = new Map<string, number>()
    layer.forEach((id, n) => {
      const parents = (incoming.get(id) ?? []).filter((p) => row.has(p))
      barycentre.set(
        id,
        parents.length === 0
          ? n
          : parents.reduce((sum, p) => sum + (row.get(p) ?? 0), 0) / parents.length,
      )
    })

    ;[...layer]
      .sort((a, b) => (barycentre.get(a) ?? 0) - (barycentre.get(b) ?? 0))
      .forEach((id, n) => {
        row.set(id, n)
      })
  })

  /* ---------------------------------------------------- coordinates */

  const tallest = Math.max(...layers.map((l) => l?.length ?? 0))

  return {
    ...def,
    nodes: def.nodes.map((node) => {
      const column = depth.get(node.id) ?? 0
      const layer = layers[column] ?? []
      // Centred per layer, so a wide one does not push a narrow one upwards.
      const offset = (tallest - layer.length) / 2
      return {
        ...node,
        x: column * COLUMN,
        y: Math.round(((row.get(node.id) ?? 0) + offset) * ROW),
      }
    }),
  }
}

/**
 * Whether anything in this definition has nowhere to go.
 *
 * A fact, not a heuristic. This used to ask whether every node sat at the
 * origin, which could not tell a file nobody had placed from a graph somebody
 * had deliberately stacked there; now an absent position says so itself.
 */
export function unplaced(def: WorkflowDefinition): boolean {
  return def.nodes.some((n) => n.x === undefined || n.y === undefined)
}

/**
 * The definition a canvas can draw.
 *
 * Laying out a graph somebody arranged by hand would be vandalism, so this
 * only computes when something is genuinely unplaced — and then it lays out
 * the whole graph rather than slotting the strays around the rest. A layout is
 * an arrangement, not a per-node opinion: dropping one unplaced node into a
 * hand-drawn diagram puts it on top of something.
 *
 * The result is for drawing. Persisting it would replace the author's file
 * with a picture of it.
 */
export function place(def: WorkflowDefinition): PlacedDefinition {
  return unplaced(def) ? layout(def) : (def as PlacedDefinition)
}
