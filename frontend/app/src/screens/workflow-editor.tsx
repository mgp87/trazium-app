import { useHotkeys } from '@tanstack/react-hotkeys'
import { Link, useNavigate, useRouter } from '@tanstack/react-router'
import {
  applyNodeChanges,
  Background,
  BackgroundVariant,
  type Connection,
  Controls,
  type Edge,
  type Node,
  type NodeChange,
  ReactFlow,
  ReactFlowProvider,
  useReactFlow,
} from '@xyflow/react'
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import '@xyflow/react/dist/style.css'
import {
  AlertTriangle,
  ArrowLeft,
  Check,
  Download,
  FileUp,
  LayoutGrid,
  Play,
  Plus,
  Redo2,
  Save,
  Undo2,
  UploadCloud,
} from 'lucide-react'
import { EnvironmentPipeline } from '#/components/environment-pipeline'
import { Inspector } from '#/components/flow/inspector'
import { defaultConfig, SPEC } from '#/components/flow/node-kinds'
import { NodePicker, NodePickerDialog } from '#/components/flow/node-picker'
import { type DefNodeData, nodeTypes } from '#/components/flow/nodes'
import { PoliciesPane } from '#/components/flow/policies'
import { RunConsole, useSimulation } from '#/components/flow/run-console'
import { SourcePane } from '#/components/flow/source'
import { VersionsPane } from '#/components/flow/versions'
import { useHoverCard } from '#/components/hover-card'
import { TriggersPanel } from '#/components/triggers-panel'
import { Btn, Field, Input, Modal, Stamp } from '#/components/ui'
import {
  createWorkflow,
  getDefinition,
  getDefinitionDraft,
  getWorkflow,
  listDefinitions,
  listEnvironments,
  listRefs,
  listRuns,
  listSecrets,
  promoteRef,
  pushDefinition,
  saveDefinitionDraft,
} from '#/lib/api/client'
import type { DefNode, NodeKind, WorkflowDefinition } from '#/lib/api/types'
import { fromYaml, hashDefinition, shortHash, toYaml, validate } from '#/lib/canon'
import { downloadYaml, readTextFile } from '#/lib/export'
import { useHistory } from '#/lib/history'
import { layout, place } from '#/lib/layout'
import { useSpace } from '#/lib/space'
import { useNarrow } from '#/lib/use-narrow'
import { cn } from '#/lib/utils'
import { m } from '#/paraglide/messages'

export async function loadWorkflowEditor(slug: string) {
  return {
    workflow: await getWorkflow(slug),
    draft: await getDefinitionDraft(slug),
    secrets: (await listSecrets()).map((s) => s.name),
    environments: await listEnvironments(),
    refs: await listRefs(slug),
    runs: await listRuns({ workflow: slug }),
    /* Every version this workflow has had. Filtered here rather than asked
       for narrowly, because the endpoint answers the organisation's list and
       one workflow's history is a handful of rows out of it. */
    versions: (await listDefinitions()).filter((d) => d.name === slug),
  }
}

type EditorData = Awaited<ReturnType<typeof loadWorkflowEditor>>

export function WorkflowEditorScreen(data: EditorData) {
  return (
    /* The canvas needs the instance to re-fit itself after layout, and the
       instance only exists inside a provider. */
    <ReactFlowProvider>
      <Editor {...data} />
    </ReactFlowProvider>
  )
}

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

type Pane = 'inspector' | 'yaml' | 'versions' | 'pipeline' | 'triggers' | 'policies' | 'run'

function Editor({ workflow, draft, secrets, environments, refs, runs, versions }: EditorData) {
  const space = useSpace()
  const [def, setDefState] = useState<WorkflowDefinition>(draft)

  /* What the canvas draws. Position is optional in a definition — somebody
     writing YAML is describing a workflow, not a drawing — so a file that
     never said where anything goes is laid out here, for display only. `def`
     stays exactly what will be hashed and pushed, because a definition on the
     server that differs from the file in the repository is the one thing this
     product cannot afford to be true. */
  const drawn = useMemo(() => place(def), [def])

  const history = useHistory(draft)

  /* Every change to the document goes through here, so undo, dirtiness and the
     canvas cannot get out of step with each other. Loading a stored version is
     `replace`, which starts a fresh history rather than making the version you
     opened something to undo past. */
  const setDef = useCallback(
    (next: WorkflowDefinition | ((prev: WorkflowDefinition) => WorkflowDefinition)) => {
      setDefState((prev) => {
        const value = typeof next === 'function' ? next(prev) : next
        history.push(value)
        return value
      })
      setDirty(true)
    },
    [history],
  )

  const replace = useCallback(
    (next: WorkflowDefinition) => {
      setDefState(next)
      history.reset(next)
    },
    [history],
  )
  const [selectedId, setSelectedId] = useState<string | null>(null)
  const [pane, setPane] = useState<Pane>('inspector')
  const [dirty, setDirty] = useState(false)
  const [saved, setSaved] = useState(false)
  const [pickerOpen, setPickerOpen] = useState(false)
  const [replayOf, setReplayOf] = useState<string | null>(null)
  const [importOpen, setImportOpen] = useState(false)
  const [importError, setImportError] = useState<string | null>(null)
  const router = useRouter()
  const [saveOpen, setSaveOpen] = useState(false)
  /* One line under the toolbar, because a push and a promotion each produce
     exactly one fact worth reading: which hash, or which pointer moved. */
  const [notice, setNotice] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const [revision, setRevision] = useState(workflow.revision)
  const narrow = useNarrow()
  const canvas = useRef<HTMLDivElement>(null)
  const flow = useReactFlow()

  /* What React Flow measured for each node, kept across renders. A ref plus a
     counter rather than state: the values are written from inside the change
     handler and only need to trigger the one re-render that hands them back. */
  const measured = useRef(new Map<string, { width: number; height: number }>())
  const [measureTick, setMeasureTick] = useState(0)

  /* Opening a stored version puts it on the canvas and starts a fresh history:
     the version you opened is where undo stops, not something to undo past. */
  const openVersion = useCallback(
    async (versionHash: string) => {
      const stored = await getDefinition(versionHash)
      replace(stored)
      setDirty(false)
      setSelectedId(null)
      setNotice(m.editor_opened_version({ hash: versionHash.slice(0, 12) }))
    },
    [replace],
  )

  /* Undo restores a whole document, which is why it does not go through
     `setDef` — that would push the restored state onto the stack it just came
     from and make redo point at where you already are. */
  const undoEdit = useCallback(() => {
    const previous = history.undo()
    if (previous) {
      setDefState(previous)
      setDirty(true)
    }
  }, [history])

  const redoEdit = useCallback(() => {
    const next = history.redo()
    if (next) {
      setDefState(next)
      setDirty(true)
    }
  }, [history])

  const sim = useSimulation(def)
  const { card: problemCard, bind: problemHover } = useHoverCard()
  /* Phases only paint while the run pane is open. Leaving them on would make
     an ordinary edit look like a half-finished run. */
  const running = pane === 'run'

  /* fitView runs once, against whatever the container measured at that moment
     — and on first paint the three-column grid has not settled, so the graph
     landed under the palette and looked like it had vanished. Re-fit after
     layout, and again whenever the canvas is actually resized. */
  // biome-ignore lint/correctness/useExhaustiveDependencies: the fit depends on the definition as a whole, not on `def.nodes.length` or `def.nodes.map` — narrowing it would re-fit the viewport on every node edit
  useEffect(() => {
    const el = canvas.current
    if (!el) return
    /* Fit, but within a readable band. A two-node draft would otherwise fill
       the canvas at 2x, and a seven-node graph in a 640px column would shrink
       to a diagram nobody can read. Below the floor the fit stops shrinking and
       the viewport anchors on the trigger instead, because the useful default
       for a graph wider than its canvas is "the start of it, legibly". */
    const FLOOR = 0.55
    const CEILING = 0.9
    const NODE_W = 228
    const NODE_H = 96
    const PAD = 0.82

    const fit = () => {
      if (def.nodes.length === 0) return
      const box = el.getBoundingClientRect()
      if (box.width === 0) return

      const minX = Math.min(...drawn.nodes.map((n) => n.x))
      const minY = Math.min(...drawn.nodes.map((n) => n.y))
      const width = Math.max(...drawn.nodes.map((n) => n.x + NODE_W)) - minX
      const height = Math.max(...drawn.nodes.map((n) => n.y + NODE_H)) - minY

      /* The fit is computed here rather than read back from fitView, because
         the store has not applied the new viewport by the time the call
         returns — reading the zoom straight after it gives the old one. */
      const fitZoom = Math.min((box.width * PAD) / width, (box.height * PAD) / height, CEILING)

      if (fitZoom >= FLOOR) {
        flow.setViewport({
          zoom: fitZoom,
          x: (box.width - width * fitZoom) / 2 - minX * fitZoom,
          y: (box.height - height * fitZoom) / 2 - minY * fitZoom,
        })
        return
      }

      /* Wider than the canvas at any readable zoom. Anchor the top-left just
         inside the edge instead of centring: reading a graph starts at the
         trigger, and centring an oversized one puts the trigger off the left
         edge where nobody looks for it. */
      flow.setViewport({
        zoom: FLOOR,
        x: 32 - minX * FLOOR,
        y: Math.max(24, (box.height - height * FLOOR) / 2) - minY * FLOOR,
      })
    }

    const frame = requestAnimationFrame(fit)
    const observer = new ResizeObserver(fit)
    observer.observe(el)
    return () => {
      cancelAnimationFrame(frame)
      observer.disconnect()
    }
    // Re-fits on mount and on resize, not on every edit: a viewport that jumps
    // while you drag a node is worse than one that is slightly off.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [flow])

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
      { hotkey: 'Mod+3', callback: () => setPane('versions') },
      { hotkey: 'Mod+4', callback: () => setPane('pipeline') },
      { hotkey: 'Mod+5', callback: () => setPane('triggers') },
      { hotkey: 'Mod+6', callback: () => setPane('policies') },
      { hotkey: 'Mod+7', callback: () => setPane('run') },
      { hotkey: 'Mod+S', callback: () => void save() },
      /* The two everybody tries within a minute of arriving. Both restore a
         whole document, so an undo after a drag puts the node back where it
         was rather than a pixel of the way. */
      { hotkey: 'Mod+Z', callback: undoEdit },
      { hotkey: 'Mod+Shift+Z', callback: redoEdit },
      /* One step, and undoable — which is what makes it safe to press on a
         graph somebody spent time arranging. */
      { hotkey: 'Mod+Shift+L', callback: () => edit(layout(def)) },
    ],
    { preventDefault: true },
  )

  const edit = useCallback(
    (next: WorkflowDefinition) => {
      setDef(next)
      setSaved(false)
    },
    [setDef],
  )

  /* Save writes the working copy back and moves nothing else: no hash is
     published, no environment ref changes. Push is the step that does. */
  const save = useCallback(async () => {
    setRevision(await saveDefinitionDraft(workflow.slug, def))
    setDirty(false)
    setSaved(true)
  }, [workflow.slug, def])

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

  /* Push publishes the version. The server hashes what it parses, so the hash
     it answers with is the one the editor has been showing all along — and if
     it ever were not, that is worth saying rather than swallowing. */
  const push = useCallback(async () => {
    setBusy(true)
    setNotice(null)
    try {
      const { hash: stored } = await pushDefinition(def)
      setNotice(
        stored === hashDefinition(def)
          ? `pushed ${shortHash(stored)}`
          : `the server stored ${shortHash(stored)}, this editor hashed ${shortHash(hashDefinition(def))}`,
      )
      await router.invalidate()
    } catch (e) {
      setNotice(e instanceof Error ? e.message : 'the push was refused')
    } finally {
      setBusy(false)
    }
  }, [def, router])

  /* Promote moves a pointer at a version that already exists, so it pushes
     first: promoting a hash the server has never seen is refused, and asking
     someone to press two buttons in the right order is a worse answer. */
  const promote = useCallback(async () => {
    if (!target) return
    setBusy(true)
    setNotice(null)
    try {
      const { hash: stored } = await pushDefinition(def)
      const moved = await promoteRef(workflow.slug, target.slug, stored)
      setNotice(`${target.name} now runs ${shortHash(moved.hash ?? stored)}`)
      await router.invalidate()
    } catch (e) {
      setNotice(e instanceof Error ? e.message : 'the promotion was refused')
    } finally {
      setBusy(false)
    }
  }, [def, target, workflow.slug, router])

  const problemByNode = useMemo(() => {
    const map = new Map<string, string>()
    for (const p of problems) {
      if (!p.nodeId) continue
      map.set(p.nodeId, PROBLEM_TEXT[p.key]({ id: p.nodeId }))
    }
    return map
  }, [problems])

  // biome-ignore lint/correctness/useExhaustiveDependencies: `measureTick` is a deliberate trigger — it is what re-runs this memo after a measurement pass, and dropping it blanks the canvas on drag again
  const nodes: Node[] = useMemo(
    () =>
      drawn.nodes.map((n) => ({
        id: n.id,
        type: 'definition',
        position: { x: n.x, y: n.y },
        selected: n.id === selectedId,
        // Handing the measurement back is what keeps the node initialised.
        measured: measured.current.get(n.id),
        data: {
          kind: n.kind,
          config: n.config,
          problem: problemByNode.get(n.id),
          phase: running ? sim.phaseFor(n.id) : undefined,
        } satisfies DefNodeData,
      })),
    [def.nodes, selectedId, problemByNode, running, sim, measureTick],
  )

  const edges: Edge[] = useMemo(
    () =>
      def.edges.map((e) => {
        const crossed = running && sim.traversed.has(e.id)
        return {
          id: e.id,
          source: e.source,
          target: e.target,
          sourceHandle: e.label ?? 'out',
          label: e.label,
          animated: crossed && sim.playing,
          style: crossed
            ? { stroke: 'var(--color-copper)', strokeWidth: 1.6 }
            : running
              ? { opacity: 0.35 }
              : undefined,
          labelStyle: { fill: 'var(--color-bone-faint)', fontSize: 11 },
          labelBgStyle: { fill: 'var(--color-ink)' },
        }
      }),
    [def.edges, running, sim],
  )

  const onNodesChange = useCallback(
    (changes: NodeChange[]) => {
      /* Measurements first.

         React Flow tells a controlled parent how big it rendered each node
         through `dimensions` changes, and expects that back on the next nodes
         array. Dropping them meant every array we handed it was, in its words,
         "a node that is not initialized" — so while a drag re-rendered the
         canvas thirty times a second the graph vanished, and only came back
         once the pointer stopped and the measuring pass caught up.

         The nodes still come from the definition; this is the one piece of
         state the definition cannot hold, because how tall a box renders is
         not part of what gets hashed and pushed. */
      let learned = false
      for (const change of changes) {
        if (change.type !== 'dimensions' || !change.dimensions) continue
        const seen = measured.current.get(change.id)
        if (seen?.width === change.dimensions.width && seen?.height === change.dimensions.height) {
          continue
        }
        measured.current.set(change.id, change.dimensions)
        learned = true
      }
      if (learned) setMeasureTick((tick) => tick + 1)

      /* Removals arrive here too — Delete on a selected node. Dropping them
         meant the key worked on edges and silently did nothing on nodes. */
      const removed = new Set(changes.filter((c) => c.type === 'remove').map((c) => c.id))
      const positionChanged = changes.some((c) => c.type === 'position')
      if (removed.size === 0 && !positionChanged) return

      for (const id of removed) measured.current.delete(id)

      const moved = applyNodeChanges(changes, nodes)
      const byId = new Map(moved.map((n) => [n.id, n.position]))

      /* Built from `drawn`, so dragging one node on a graph that arrived
         without positions commits the whole inferred layout rather than
         pinning that one node and leaving the rest to be re-inferred around
         it. Somebody who drags a node has decided where things go; from then
         on the file says so. */
      edit({
        ...def,
        nodes: drawn.nodes
          .filter((n) => !removed.has(n.id))
          .map((n) => {
            const p = byId.get(n.id)
            return p ? { ...n, x: p.x, y: p.y } : n
          }),
        edges: def.edges.filter((e) => !removed.has(e.source) && !removed.has(e.target)),
      })
      if (selectedId && removed.has(selectedId)) setSelectedId(null)
    },
    [def, drawn, nodes, edit, selectedId],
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
          {
            id: edgeId(conn.source, conn.target, label),
            source: conn.source,
            target: conn.target,
            label,
          },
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
      /* From `drawn`, not `def`. Dropping a placed node into a file that never
         declared positions would leave the graph half-placed, and the next
         render would lay the whole thing out — moving the node away from where
         it was just dropped. Placing something is a decision about the whole
         diagram. */
      edit({ ...def, nodes: [...drawn.nodes, node] })
      setSelectedId(id)
      setPane('inspector')
    },
    [def, drawn, edit],
  )

  const selected = def.nodes.find((n) => n.id === selectedId) ?? null

  /* What the selected node is wired to, downstream. This is the candidate set
     for any field that names other nodes — an agent's tools, a constraint's
     allow list — so those can never reference a box that is not connected. */
  const connected = useMemo(() => {
    if (!selected) return []
    return def.edges
      .filter((e) => e.source === selected.id)
      .map((e) => def.nodes.find((n) => n.id === e.target))
      .filter((n): n is DefNode => Boolean(n))
      .map((n) => ({ id: n.id, label: SPEC.get(n.kind)?.label() ?? n.kind }))
  }, [def, selected])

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

  /* One reader for both directions. `replace` swaps the whole graph; `merge`
     drops the file's nodes onto the canvas, which is what a single exported
     box is for. Ids that already exist are suffixed rather than overwritten —
     an import must never silently reconfigure a node already on the canvas. */
  const importFile = useCallback(
    async (mode: 'replace' | 'merge') => {
      const file = await readTextFile('.yaml,.yml,text/yaml')
      if (!file) return
      try {
        const parsed = fromYaml(file.text)
        /* A file written by hand, or by a tool, usually has no positions —
           every node would land on top of every other, which reads as an
           import that failed. Laid out only when nothing was placed: doing it
           to a graph somebody arranged is vandalism rather than help. */
        const incoming = place(parsed)
        if (mode === 'replace') {
          /* The file names the graph; the workflow names itself. Taking the
             file's name too would let an import silently rename the workflow
             it was dropped into. */
          edit({ ...incoming, name: def.name })
          setSelectedId(null)
        } else {
          const taken = new Set(def.nodes.map((n) => n.id))
          const renamed = new Map<string, string>()
          for (const n of incoming.nodes) {
            let id = n.id
            let i = 2
            while (taken.has(id)) id = `${n.id}_${i++}`
            taken.add(id)
            renamed.set(n.id, id)
          }
          const offset = def.nodes.length === 0 ? 0 : 40
          edit({
            ...def,
            nodes: [
              // Same reason as `addNode`: what arrives is placed, so what is
              // already here has to be too.
              ...drawn.nodes,
              ...incoming.nodes.map((n) => ({
                ...n,
                id: renamed.get(n.id) ?? n.id,
                x: n.x + offset,
                y: n.y + offset,
              })),
            ],
            edges: [
              ...def.edges,
              ...incoming.edges.map((e) => {
                const source = renamed.get(e.source) ?? e.source
                const target = renamed.get(e.target) ?? e.target
                return {
                  ...e,
                  source,
                  target,
                  id: edgeId(source, target, e.label),
                }
              }),
            ],
          })
          setSelectedId(renamed.get(incoming.nodes[0].id) ?? null)
        }
        setImportOpen(false)
        setImportError(null)
      } catch (error) {
        setImportError(error instanceof Error ? error.message : String(error))
      }
    },
    [def, drawn, edit],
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
          to={space.workflows.to}
          params={space.workflows.params as never}
          className="app-label inline-flex items-center gap-2 text-bone-faint hover:text-copper transition-colors"
        >
          <ArrowLeft className="size-3.5" />
          {m.wf_title()}
        </Link>

        <span className="app-title text-bone">{workflow.name}</span>

        <span className="flex items-center gap-2">
          <span className="app-label text-bone-faint">{m.common_definition()}</span>
          <span className="app-data text-copper" title={hash}>
            {shortHash(hash)}
          </span>
          <span className="app-label text-bone-faint">
            {m.editor_revision({ n: String(revision) })}
          </span>
          {dirty ? (
            <Stamp tone="wait">{m.editor_unsaved()}</Stamp>
          ) : saved ? (
            <Stamp tone="ok">
              <Check className="size-3" />
              {m.editor_saved()}
            </Stamp>
          ) : null}
        </span>

        <span className="flex flex-wrap items-center gap-2 lg:ml-auto">
          <Btn variant="ghost" size="sm" className="lg:hidden" onClick={() => setPickerOpen(true)}>
            <Plus className="size-3.5" />
            {m.editor_quick_add()}
          </Btn>
          {problems.length === 0 ? (
            <Stamp tone="ok">
              <Check className="size-3" />
              {m.editor_valid()}
            </Stamp>
          ) : (
            /* The count is not the answer; the problems are. Hovering names
               every one of them, and clicking jumps to the first node that
               carries a fixable problem. */
            <button
              type="button"
              onClick={() => {
                const first = problems.find((p) => p.nodeId)
                if (first?.nodeId) setSelectedId(first.nodeId)
                setPane('inspector')
              }}
              {...problemHover({
                title: m.editor_invalid({ count: String(problems.length) }),
                rows: problems.map((p, i) => ({
                  label: p.nodeId ?? m.editor_problem_definition(),
                  value: PROBLEM_TEXT[p.key]({ id: p.nodeId ?? '' }),
                  prose: true,
                  // Two problems can share a node id, so the index disambiguates.
                  key: `${p.key}-${p.nodeId ?? i}`,
                })),
                linkLabel: m.editor_problem_open(),
              })}
            >
              <Stamp tone="bad">
                <AlertTriangle className="size-3" />
                {m.editor_invalid({ count: String(problems.length) })}
              </Stamp>
            </button>
          )}
          <Btn
            variant="ghost"
            size="sm"
            onClick={() => {
              setPane('run')
              sim.reset()
              sim.play()
            }}
            disabled={sim.order.length === 0}
          >
            <Play className="size-3.5" />
            {m.editor_run()}
          </Btn>

          {/* Before anything destructive on the bar, because that is the
              order somebody reaches for them: try a thing, take it back. */}
          <Btn
            variant="ghost"
            size="sm"
            onClick={undoEdit}
            disabled={!history.canUndo}
            aria-label={m.editor_undo()}
            title={`${m.editor_undo()}  ⌘Z`}
          >
            <Undo2 className="size-3.5" />
          </Btn>
          <Btn
            variant="ghost"
            size="sm"
            onClick={redoEdit}
            disabled={!history.canRedo}
            aria-label={m.editor_redo()}
            title={`${m.editor_redo()}  ⇧⌘Z`}
          >
            <Redo2 className="size-3.5" />
          </Btn>

          <Btn
            variant="ghost"
            size="sm"
            onClick={() => edit(layout(def))}
            disabled={def.nodes.length < 2}
            aria-label={m.editor_tidy()}
            title={`${m.editor_tidy()}  ⇧⌘L`}
          >
            <LayoutGrid className="size-3.5" />
          </Btn>

          <Btn variant="ghost" size="sm" onClick={() => setImportOpen(true)}>
            <FileUp className="size-3.5" />
            {m.editor_import()}
          </Btn>

          <Btn
            variant="ghost"
            size="sm"
            onClick={() => downloadYaml(`${workflow.slug}.trazium.yaml`, yaml)}
          >
            <Download className="size-3.5" />
            {m.editor_export()}
          </Btn>

          <Btn variant="ghost" size="sm" onClick={() => setSaveOpen(true)} disabled={!dirty}>
            <Save className="size-3.5" />
            {m.common_save()}
          </Btn>

          <Btn
            variant="ghost"
            size="sm"
            disabled={problems.length > 0 || !target || busy}
            onClick={() => void promote()}
          >
            {target ? m.editor_promote_to({ env: target.name }) : m.editor_promote_done()}
          </Btn>
          <Btn
            variant="primary"
            size="sm"
            disabled={problems.length > 0 || busy}
            onClick={() => void push()}
          >
            <UploadCloud className="size-3.5" />
            {m.editor_push()}
          </Btn>
        </span>
      </header>

      {/* What the last push or promotion did, in one line. It stays until the
          next one, because a message that vanishes on a timer is a message
          somebody misses. */}
      {notice ? (
        <output className="shrink-0 app-data border-b border-rule px-5 py-2 text-bone-faint">
          {notice}
        </output>
      ) : null}

      <div className="flex-1 grid grid-cols-1 lg:grid-cols-[200px_minmax(0,1fr)_360px] min-h-0">
        {/* ----------------------------------------------------- palette */}
        <aside className="hidden lg:flex flex-col border-r border-rule bg-ink-deep min-h-0">
          <NodePicker onPick={(kind) => addNode(kind)} className="h-full" />
        </aside>

        {/* ------------------------------------------------------ canvas */}
        {/* biome-ignore lint/a11y/noStaticElementInteractions: a drop target, not a control — the same node is added by clicking or pressing Enter in the picker beside it */}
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
              edit({
                ...def,
                edges: def.edges.filter((e) => !removed.some((r) => r.id === e.id)),
              })
            }
            /* Both keys, because half the people who reach for "remove this"
               reach for Backspace and the other half for Delete. */
            deleteKeyCode={['Delete', 'Backspace']}
            nodesDraggable={!running}
            minZoom={0.15}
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
                ['yaml', m.editor_source()],
                ['versions', m.editor_history()],
                ['pipeline', m.env_pipeline()],
                ['triggers', m.editor_triggers()],
                ['policies', m.policies_tab()],
                ['run', m.editor_run()],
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
                  <span
                    className="absolute inset-x-0 -bottom-px h-0.5 bg-copper"
                    aria-hidden="true"
                  />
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
                  connected={connected}
                  takenIds={def.nodes.map((n) => n.id).filter((id) => id !== selected?.id)}
                  problem={selected ? problemByNode.get(selected.id) : undefined}
                  onChange={(config) =>
                    selected &&
                    edit({
                      ...def,
                      nodes: def.nodes.map((n) => (n.id === selected.id ? { ...n, config } : n)),
                    })
                  }
                  onRename={renameNode}
                  onDelete={deleteNode}
                />
              </>
            ) : pane === 'yaml' ? (
              <SourcePane def={def} onChange={setDef} dirty={dirty} hash={hash} />
            ) : pane === 'versions' ? (
              <VersionsPane
                versions={versions}
                refs={refs}
                current={hash}
                def={def}
                dirty={dirty}
                onOpen={openVersion}
              />
            ) : pane === 'policies' ? (
              <PoliciesPane slug={workflow.slug} />
            ) : pane === 'triggers' ? (
              <TriggersPanel
                slug={workflow.slug}
                envs={environments.filter((e) => e.kind !== 'draft').map((e) => e.slug)}
                nodes={def.nodes.map((n) => n.id)}
              />
            ) : pane === 'pipeline' ? (
              <EnvironmentPipeline
                environments={environments}
                refs={refs}
                draftHash={shortHash(hash)}
                dirty={dirty}
              />
            ) : (
              <RunConsole
                def={def}
                sim={sim}
                runs={runs}
                replayOf={replayOf}
                onReplayOf={setReplayOf}
                selectedId={selectedId}
                onSelect={setSelectedId}
              />
            )}
          </div>
        </aside>
      </div>

      {problemCard}

      <NodePickerDialog
        open={pickerOpen}
        onPick={(kind) => addNode(kind)}
        onClose={() => setPickerOpen(false)}
      />

      <SaveDialog
        open={saveOpen}
        def={def}
        nextRevision={revision + 1}
        onClose={() => setSaveOpen(false)}
        onSaveVersion={async () => {
          await save()
          setSaveOpen(false)
        }}
      />

      <Modal
        open={importOpen}
        onClose={() => {
          setImportOpen(false)
          setImportError(null)
        }}
        title={m.editor_import()}
        description={m.editor_import_hint()}
        footer={
          <>
            <Btn
              size="sm"
              variant="quiet"
              onClick={() => {
                setImportOpen(false)
                setImportError(null)
              }}
            >
              {m.common_cancel()}
            </Btn>
            <Btn size="sm" variant="ghost" onClick={() => void importFile('merge')}>
              <FileUp className="size-3.5" />
              {m.editor_import_nodes()}
            </Btn>
            <Btn size="sm" variant="primary" onClick={() => void importFile('replace')}>
              <FileUp className="size-3.5" />
              {m.editor_import_pick()}
            </Btn>
          </>
        }
      >
        <p className="text-bone-dim">{m.editor_import_replaces()}</p>
        <p className="text-bone-dim">{m.editor_import_merges()}</p>
        {importError && (
          <p className="app-micro text-vermillion border border-vermillion/50 bg-vermillion/8 px-3 py-2">
            {importError}
          </p>
        )}
      </Modal>
    </div>
  )
}

/* Saving is two different intentions wearing one button.

   "New version" advances this workflow's revision and leaves every environment
   pointer where it was. "New workflow" forks the graph into its own slug, which
   is what people actually want when they are about to try something they may
   not keep. Neither pushes: promotion is still a separate, deliberate act. */
function SaveDialog({
  open,
  def,
  nextRevision,
  onClose,
  onSaveVersion,
}: {
  open: boolean
  def: WorkflowDefinition
  nextRevision: number
  onClose: () => void
  onSaveVersion: () => Promise<void>
}) {
  const space = useSpace()
  const navigate = useNavigate()
  const [mode, setMode] = useState<'version' | 'fork'>('version')
  const [name, setName] = useState('')
  const [error, setError] = useState<string | null>(null)

  const submit = async () => {
    if (mode === 'version') return onSaveVersion()
    try {
      const created = await createWorkflow({
        name,
        description: '',
        trigger: 'manual',
        projectId: null,
        definition: def,
      })
      onClose()
      await navigate({
        to: space.workflow(created.slug).to,
        params: space.workflow(created.slug).params,
      } as never)
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    }
  }

  return (
    <Modal
      open={open}
      onClose={onClose}
      title={m.common_save()}
      description={m.editor_save_hint()}
      footer={
        <>
          <Btn size="sm" variant="quiet" onClick={onClose}>
            {m.common_cancel()}
          </Btn>
          <Btn
            size="sm"
            variant="primary"
            disabled={mode === 'fork' && !name.trim()}
            onClick={() => void submit()}
          >
            {m.common_save()}
          </Btn>
        </>
      }
    >
      <div className="grid gap-px bg-rule border border-rule">
        {(
          [
            [
              'version',
              m.editor_save_version({ n: String(nextRevision) }),
              m.editor_save_version_hint(),
            ],
            ['fork', m.editor_save_fork(), m.editor_save_fork_hint()],
          ] as const
        ).map(([value, label, hint]) => (
          <label
            key={value}
            className={cn(
              'flex gap-3 p-4 bg-ink-raised transition-colors',
              mode === value ? 'bg-copper/8' : 'hover:bg-rule/40',
            )}
          >
            <input
              type="radio"
              name="save-mode"
              checked={mode === value}
              onChange={() => setMode(value)}
              className="accent-copper mt-1 shrink-0"
            />
            <span className="min-w-0">
              <span className={cn('block', mode === value ? 'text-copper' : 'text-bone')}>
                {label}
              </span>
              <span className="app-micro text-bone-faint block mt-1 leading-snug">{hint}</span>
            </span>
          </label>
        ))}
      </div>

      {mode === 'fork' && (
        <Field label={m.common_name()} hint={m.wf_new_name_hint()} error={error ?? undefined}>
          <Input value={name} onChange={(e) => setName(e.target.value)} />
        </Field>
      )}
    </Modal>
  )
}
