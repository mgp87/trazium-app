import { useCallback, useMemo, useRef, useState } from 'react'
import { useHotkeys } from '@tanstack/react-hotkeys'
import { Link, createFileRoute } from '@tanstack/react-router'
import {
  Background,
  BackgroundVariant,
  Controls,
  ReactFlow,
  applyNodeChanges,
  type Connection,
  type Edge,
  type Node,
  type NodeChange,
} from '@xyflow/react'
import '@xyflow/react/dist/style.css'
import { AlertTriangle, ArrowLeft, Check, Plus, UploadCloud } from 'lucide-react'
import {
  getWorkflow,
  getDefinitionDraft,
  listSecrets,
  listEnvironments,
  listRefs,
} from '#/lib/api/client'
import { hashDefinition, toYaml, validate } from '#/lib/canon'
import { nodeTypes, type DefNodeData } from '#/components/flow/nodes'
import { NodePicker, NodePickerDialog } from '#/components/flow/node-picker'
import { Inspector } from '#/components/flow/inspector'
import { defaultConfig } from '#/components/flow/node-kinds'
import { Btn, Stamp } from '#/components/ui'
import { Code } from '#/components/code'
import { EnvironmentPipeline } from '#/components/environment-pipeline'
import { cn } from '#/lib/utils'
import { useNarrow } from '#/lib/use-narrow'
import { m } from '#/paraglide/messages'
import type { DefNode, NodeKind, WorkflowDefinition } from '#/lib/api/types'

export const Route = createFileRoute('/workflows/$slug')({
  loader: async ({ params }) => ({
    workflow: await getWorkflow(params.slug),
    draft: await getDefinitionDraft(),
    secrets: (await listSecrets()).map((s) => s.name),
    environments: await listEnvironments(),
    refs: await listRefs(params.slug),
  }),
  component: Editor,
})

/* An edge is identified by its endpoints and handle, so the id stays correct
   when a node is renamed. */
const edgeId = (source: string, target: string, label?: string) =>
  `e_${source}__${target}__${label ?? 'out'}`

const PROBLEM_TEXT = {
  editor_err_no_trigger: m.editor_err_no_trigger,
  editor_err_many_triggers: m.editor_err_many_triggers,
  editor_err_orphan: m.editor_err_orphan,
  editor_err_missing_secret: m.editor_err_missing_secret,
}

function Editor() {
  const { workflow, draft, secrets, environments, refs } = Route.useLoaderData()
  const [def, setDef] = useState<WorkflowDefinition>(draft)
  const [selectedId, setSelectedId] = useState<string | null>(null)
  const [pane, setPane] = useState<'inspector' | 'yaml' | 'pipeline'>('inspector')
  const [dirty, setDirty] = useState(false)
  const [pickerOpen, setPickerOpen] = useState(false)
  const narrow = useNarrow()
  const canvas = useRef<HTMLDivElement>(null)

  /* Adding a node is the editor's most frequent action, so it gets the
     command-palette shortcut people already have in their fingers. */
  useHotkeys(
    [
      { hotkey: 'Mod+K', callback: () => setPickerOpen((open) => !open) },
      // Escape backs out one level: the palette first, then the selection.
      {
        hotkey: 'Escape',
        callback: () => (pickerOpen ? setPickerOpen(false) : setSelectedId(null)),
      },
      { hotkey: 'Mod+1', callback: () => setPane('inspector') },
      { hotkey: 'Mod+2', callback: () => setPane('yaml') },
      { hotkey: 'Mod+3', callback: () => setPane('pipeline') },
    ],
    { preventDefault: true },
  )

  const edit = useCallback((next: WorkflowDefinition) => {
    setDef(next)
    setDirty(true)
  }, [])

  /* Everything below is derived from the definition: the hash and the YAML
     cannot drift from what the canvas shows, because there is one source. */
  const problems = useMemo(() => validate(def, secrets), [def, secrets])
  const yaml = useMemo(() => toYaml(def), [def])
  const hash = useMemo(() => hashDefinition(def), [def])

  /* The promotion target follows the ladder the organisation configured, so it
     is the first stage in rank order that does not already hold this hash —
     never a fixed next stage. */
  const target = useMemo(() => {
    const holds = new Set(refs.filter((r) => r.hash === hash).map((r) => r.env))
    return environments
      .filter((e) => e.kind !== 'draft')
      .sort((a, b) => a.rank - b.rank)
      .find((e) => !holds.has(e.slug))
  }, [environments, refs, hash])

  const problemByNode = useMemo(() => {
    const map = new Map<string, string>()
    for (const p of problems) {
      if (!p.nodeId) continue
      map.set(p.nodeId, PROBLEM_TEXT[p.key]({ id: p.nodeId }))
    }
    return map
  }, [problems])

  const nodes: Node[] = useMemo(
    () =>
      def.nodes.map((n) => ({
        id: n.id,
        type: 'definition',
        position: { x: n.x, y: n.y },
        selected: n.id === selectedId,
        data: {
          kind: n.kind,
          config: n.config,
          problem: problemByNode.get(n.id),
        } satisfies DefNodeData,
      })),
    [def.nodes, selectedId, problemByNode],
  )

  const edges: Edge[] = useMemo(
    () =>
      def.edges.map((e) => ({
        id: e.id,
        source: e.source,
        target: e.target,
        sourceHandle: e.label ?? 'out',
        label: e.label,
        labelStyle: { fill: 'var(--color-bone-faint)', fontSize: 11 },
        labelBgStyle: { fill: 'var(--color-ink)' },
      })),
    [def.edges],
  )

  const onNodesChange = useCallback(
    (changes: NodeChange[]) => {
      /* Removals arrive here too — Delete on a selected node. Dropping them
         meant the key worked on edges and silently did nothing on nodes. */
      const removed = new Set(
        changes.filter((c) => c.type === 'remove').map((c) => c.id),
      )
      const positionChanged = changes.some((c) => c.type === 'position')
      if (removed.size === 0 && !positionChanged) return

      const moved = applyNodeChanges(changes, nodes)
      const byId = new Map(moved.map((n) => [n.id, n.position]))

      edit({
        ...def,
        nodes: def.nodes
          .filter((n) => !removed.has(n.id))
          .map((n) => {
            const p = byId.get(n.id)
            return p ? { ...n, x: p.x, y: p.y } : n
          }),
        edges: def.edges.filter(
          (e) => !removed.has(e.source) && !removed.has(e.target),
        ),
      })
      if (selectedId && removed.has(selectedId)) setSelectedId(null)
    },
    [def, nodes, edit, selectedId],
  )

  const onConnect = useCallback(
    (conn: Connection) => {
      if (!conn.source || !conn.target || conn.source === conn.target) return
      const label = conn.sourceHandle && conn.sourceHandle !== 'out' ? conn.sourceHandle : undefined
      const exists = def.edges.some(
        (e) => e.source === conn.source && e.target === conn.target && e.label === label,
      )
      if (exists) return
      edit({
        ...def,
        edges: [
          ...def.edges,
          { id: edgeId(conn.source, conn.target, label), source: conn.source, target: conn.target, label },
        ],
      })
    },
    [def, edit],
  )

  const addNode = useCallback(
    (kind: NodeKind, at?: { x: number; y: number }) => {
      const base = kind.split('.').pop() ?? 'node'
      let id = base
      let n = 2
      while (def.nodes.some((node) => node.id === id)) id = `${base}_${n++}`
      const node: DefNode = {
        id,
        kind,
        x: at?.x ?? 120,
        y: at?.y ?? 320,
        config: defaultConfig(kind),
      }
      edit({ ...def, nodes: [...def.nodes, node] })
      setSelectedId(id)
      setPane('inspector')
    },
    [def, edit],
  )

  const selected = def.nodes.find((n) => n.id === selectedId) ?? null

  const renameNode = useCallback(
    (nextId: string) => {
      if (!selected || !nextId || def.nodes.some((n) => n.id === nextId && n.id !== selected.id)) {
        return
      }
      edit({
        ...def,
        nodes: def.nodes.map((n) => (n.id === selected.id ? { ...n, id: nextId } : n)),
        edges: def.edges.map((e) => {
          const source = e.source === selected.id ? nextId : e.source
          const target = e.target === selected.id ? nextId : e.target
          // Rebuild the id too: it encodes the endpoints, and a stale one can
          // collide with an edge added later between the same pair.
          return { ...e, source, target, id: edgeId(source, target, e.label) }
        }),
      })
      setSelectedId(nextId)
    },
    [def, selected, edit],
  )

  const deleteNode = useCallback(() => {
    if (!selected) return
    edit({
      ...def,
      nodes: def.nodes.filter((n) => n.id !== selected.id),
      edges: def.edges.filter((e) => e.source !== selected.id && e.target !== selected.id),
    })
    setSelectedId(null)
  }, [def, selected, edit])

  return (
    <div className="-mx-5 md:-mx-8 -my-8 flex flex-col h-[calc(100dvh-57px)]">
      {/* ------------------------------------------------------- header */}
      <header className="shrink-0 border-b border-rule px-5 py-3 flex flex-wrap items-center gap-x-5 gap-y-2">
        <Link
          to="/workflows"
          className="app-label inline-flex items-center gap-2 text-bone-faint hover:text-copper transition-colors"
        >
          <ArrowLeft className="size-3.5" />
          {m.wf_title()}
        </Link>

        <span className="app-title text-bone">{workflow.name}</span>

        <span className="flex items-center gap-2">
          <span className="app-label text-bone-faint">{m.common_definition()}</span>
          <span className="app-data text-copper">{hash}</span>
          {dirty && <Stamp tone="wait">{m.editor_unsaved()}</Stamp>}
        </span>

        <span className="flex flex-wrap items-center gap-2 lg:ml-auto">
          <Btn
            variant="ghost"
            size="sm"
            className="lg:hidden"
            onClick={() => setPickerOpen(true)}
          >
            <Plus className="size-3.5" />
            {m.editor_quick_add()}
          </Btn>
          {problems.length === 0 ? (
            <Stamp tone="ok">
              <Check className="size-3" />
              {m.editor_valid()}
            </Stamp>
          ) : (
            <Stamp tone="bad">
              <AlertTriangle className="size-3" />
              {m.editor_invalid({ count: String(problems.length) })}
            </Stamp>
          )}
          <Btn variant="ghost" size="sm" disabled={problems.length > 0 || !target}>
            {target ? m.editor_promote_to({ env: target.name }) : m.editor_promote_done()}
          </Btn>
          <Btn variant="primary" size="sm" disabled={problems.length > 0}>
            <UploadCloud className="size-3.5" />
            {m.editor_push()}
          </Btn>
        </span>
      </header>

      <div className="flex-1 grid grid-cols-1 lg:grid-cols-[200px_minmax(0,1fr)_360px] min-h-0">
        {/* ----------------------------------------------------- palette */}
        <aside className="hidden lg:flex flex-col border-r border-rule bg-ink-deep min-h-0">
          <NodePicker onPick={(kind) => addNode(kind)} className="h-full" />
        </aside>

        {/* ------------------------------------------------------ canvas */}
        <div
          ref={canvas}
          className="relative min-h-[240px] lg:min-h-[420px]"
          onDragOver={(e) => e.preventDefault()}
          onDrop={(e) => {
            e.preventDefault()
            const kind = e.dataTransfer.getData('application/trazium') as NodeKind
            if (!kind) return
            const rect = canvas.current?.getBoundingClientRect()
            addNode(kind, {
              x: e.clientX - (rect?.left ?? 0) - 114,
              y: e.clientY - (rect?.top ?? 0) - 40,
            })
          }}
        >
          <ReactFlow
            nodes={nodes}
            edges={edges}
            nodeTypes={nodeTypes}
            onNodesChange={onNodesChange}
            onConnect={onConnect}
            onNodeClick={(_, node) => {
              setSelectedId(node.id)
              setPane('inspector')
            }}
            onPaneClick={() => setSelectedId(null)}
            onEdgesDelete={(removed) =>
              edit({ ...def, edges: def.edges.filter((e) => !removed.some((r) => r.id === e.id)) })
            }
            fitView
            preventScrolling={!narrow}
            zoomOnScroll={!narrow}
            proOptions={{ hideAttribution: true }}
            defaultEdgeOptions={{ type: 'smoothstep' }}
            colorMode="dark"
          >
            <Background variant={BackgroundVariant.Dots} gap={22} size={1} color="#2b3a52" />
            <Controls showInteractive={false} />
          </ReactFlow>
          {narrow && (
            <p className="app-micro text-bone-faint absolute left-3 bottom-3 pointer-events-none">
              {m.editor_canvas_overview()}
            </p>
          )}
        </div>

        {/* ------------------------------------------------------- panel */}
        <aside className="border-t lg:border-t-0 lg:border-l border-rule flex flex-col min-h-0 bg-ink-deep">
          <div className="flex border-b border-rule shrink-0" role="tablist">
            {(
              [
                ['inspector', m.editor_inspector()],
                ['yaml', m.editor_yaml()],
                ['pipeline', m.env_pipeline()],
              ] as const
            ).map(([key, label]) => (
              <button
                key={key}
                type="button"
                role="tab"
                aria-selected={pane === key}
                onClick={() => setPane(key)}
                className={cn(
                  'app-label relative px-4 py-3 transition-colors',
                  pane === key ? 'text-copper' : 'text-bone-faint hover:text-bone',
                )}
              >
                {pane === key && (
                  <span className="absolute inset-x-0 -bottom-px h-0.5 bg-copper" aria-hidden="true" />
                )}
                {label}
              </button>
            ))}
          </div>

          <div className="flex-1 overflow-y-auto min-h-0">
            {pane === 'inspector' ? (
              <>
                {problems.length > 0 && (
                  <ul className="border-b border-vermillion/50 bg-vermillion/8">
                    {problems.map((p, i) => (
                      <li
                        key={`${p.key}-${p.nodeId ?? i}`}
                        className="app-micro text-vermillion px-4 py-2.5 flex gap-2"
                      >
                        <AlertTriangle className="size-3.5 shrink-0 mt-px" />
                        {PROBLEM_TEXT[p.key]({ id: p.nodeId ?? '' })}
                      </li>
                    ))}
                  </ul>
                )}
                <Inspector
                  node={selected}
                  knownSecrets={secrets}
                  takenIds={def.nodes.map((n) => n.id).filter((id) => id !== selected?.id)}
                  problem={selected ? problemByNode.get(selected.id) : undefined}
                  onChange={(config) =>
                    selected &&
                    edit({
                      ...def,
                      nodes: def.nodes.map((n) =>
                        n.id === selected.id ? { ...n, config } : n,
                      ),
                    })
                  }
                  onRename={renameNode}
                  onDelete={deleteNode}
                />
              </>
            ) : pane === 'yaml' ? (
              <div>
                <p className="app-micro text-bone-faint px-4 py-3 border-b border-rule">
                  {m.editor_hash_live()}
                </p>
                <Code code={yaml} lang="yaml" />
              </div>
            ) : (
              <EnvironmentPipeline
                environments={environments}
                refs={refs}
                draftHash={hash}
                dirty={dirty}
              />
            )}
          </div>
        </aside>
      </div>

      <NodePickerDialog
        open={pickerOpen}
        onPick={(kind) => addNode(kind)}
        onClose={() => setPickerOpen(false)}
      />
    </div>
  )
}
