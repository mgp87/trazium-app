import type { WorkflowDefinition } from './api/types'

/* Putting a graph where somebody can read it.

   A workflow arrives without positions more often than you would think: an
   import, a paste, a definition somebody wrote by hand, and — soon — one a
   model wrote. Every node lands at the origin and the canvas shows one node on
   top of eight others, which reads as "the import failed".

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

export function layout(def: WorkflowDefinition): WorkflowDefinition {
  if (def.nodes.length === 0) return def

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
 * Whether a definition arrived with nowhere to put anything.
 *
 * Every node at the origin means positions were never written — an import, a
 * hand-written file, something a model produced. Laying that out is help; doing
 * it to a graph somebody arranged deliberately is vandalism, so this is the
 * question the editor asks before it touches anything.
 */
export function unplaced(def: WorkflowDefinition): boolean {
  return def.nodes.length > 1 && def.nodes.every((n) => n.x === 0 && n.y === 0)
}
