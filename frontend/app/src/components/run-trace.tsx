import {
  Background,
  BackgroundVariant,
  Controls,
  type Edge,
  Handle,
  type Node,
  type NodeProps,
  Position,
  ReactFlow,
  ReactFlowProvider,
  useReactFlow,
} from '@xyflow/react'
import { useEffect, useMemo, useState } from 'react'
import '@xyflow/react/dist/style.css'
import { Check, ChevronRight, Copy, Crosshair, X } from 'lucide-react'
import type { DefNode, StepDetail, StepPhase, StepState, WorkflowDefinition } from '#/lib/api/types'
import { absolute, duration } from '#/lib/format'
import { place } from '#/lib/layout'
import { useNarrow } from '#/lib/use-narrow'
import { cn } from '#/lib/utils'
import { m } from '#/paraglide/messages'
import { getLocale } from '#/paraglide/runtime'
import { Code } from './code'
import { ConfigList } from './flow/config-list'
import { SPEC } from './flow/node-kinds'
import { Btn, Hash, Stamp } from './ui'

/* RunTrace — the run drawn on the definition it ran.

   Two inputs, kept strictly apart. The graph is the definition: the artefact
   that was hashed, promoted and signed, so layout never moves because a run
   went differently. The state is a separate array keyed by node id, painted on
   top. That separation is what lets an old run render its own shape, and it is
   why this component holds no fixtures and fetches nothing by itself.

   The reading it has to support is "which way did it actually go" — answered
   by the trail, not by comparing timestamps. Traversed edges are solid ink;
   the edge being traversed right now marches; branches never taken sit at low
   opacity and stay legible as roads not travelled. */

export interface RunTraceProps {
  definition: WorkflowDefinition
  steps: StepState[]
  /** Fetched when a step is opened, never before — payloads can be megabytes. */
  loadStep: (node: string) => Promise<StepDetail>
  /** Traversed and currently-traversed edge ids, folded by the caller. */
  trail: { traversed: Set<string>; active: Set<string> }
  /** A live run keeps the running step in view unless the reader turns it off. */
  live?: boolean
  /** Start a second attempt from this step's first chain position. */
  onReplay?: (fromSeq: number) => void
}

/* Roads not travelled stay legible. They used to sit at a quarter opacity,
   which read as "broken render" and left no headroom — filtering could not dim
   them any further because they were already invisible. At ~0.6 they are
   clearly secondary, and dropping to 0.12 under a filter is a change you
   cannot miss. */
const PHASE_RING: Record<StepPhase, string> = {
  pending: 'border-rule opacity-65',
  running: 'border-copper trace-pulse',
  completed: 'border-rule-strong',
  failed: 'border-vermillion bg-vermillion/12',
  skipped: 'border-rule opacity-60',
  waiting_approval: 'border-copper border-dashed',
  diverged: 'border-vermillion bg-vermillion/12',
}

const PHASE_LABEL: Record<StepPhase, () => string> = {
  pending: m.trace_pending,
  running: m.trace_running,
  completed: m.trace_completed,
  failed: m.trace_failed,
  skipped: m.trace_skipped,
  waiting_approval: m.trace_waiting,
  diverged: m.trace_diverged,
}

type TraceData = Record<string, unknown> & {
  kind: string
  step: StepState
  /** Set when a state filter is on and this step is not one of the chosen. */
  dimmed?: boolean
}

function TraceNode({ id, data, selected }: NodeProps) {
  const { kind, step, dimmed } = data as TraceData
  const spec = SPEC.get(kind as never)
  const locale = getLocale()
  const Icon = spec?.icon

  return (
    <div
      className={cn(
        'relative w-[220px] border bg-ink-raised',
        // Opacity is animated so a filter reads as the canvas responding
        // rather than as a redraw.
        'transition-[opacity,border-color,background-color] duration-300 ease-out',
        PHASE_RING[step.phase],
        /* Filtering dims rather than hides: the shape of the run is the point,
           and a graph with holes in it is unreadable. */
        dimmed && 'opacity-12',
        selected && 'border-copper bg-copper/8 opacity-100',
      )}
      /* The native tooltip is the touch-safe path: no hover, no lost content. */
      title={`${id} · ${PHASE_LABEL[step.phase]()}${
        step.durationMs === null ? '' : ` · ${duration(step.durationMs, locale)}`
      }`}
    >
      <Handle type="target" position={Position.Left} id="in" />
      <div className="px-3 py-2.5">
        <p className="flex items-center gap-2">
          {Icon && <Icon className="size-3.5 shrink-0 text-bone-faint" strokeWidth={1.7} />}
          <span className="app-data text-bone truncate">{id}</span>
        </p>
        <p className="flex items-baseline justify-between gap-2 mt-1.5">
          <span
            className={cn(
              'app-micro',
              step.phase === 'failed' || step.phase === 'diverged'
                ? 'text-vermillion'
                : step.phase === 'running' || step.phase === 'waiting_approval'
                  ? 'text-copper'
                  : 'text-bone-faint',
            )}
          >
            {PHASE_LABEL[step.phase]()}
          </span>
          {step.durationMs !== null && (
            <span className="app-data text-bone-faint">{duration(step.durationMs, locale)}</span>
          )}
        </p>
      </div>
      <Handle type="source" position={Position.Right} id="out" />
    </div>
  )
}

const nodeTypes = { trace: TraceNode }

export function RunTrace(props: RunTraceProps) {
  return (
    <ReactFlowProvider>
      <TraceCanvas {...props} />
    </ReactFlowProvider>
  )
}

const FILTERABLE: StepPhase[] = [
  'running',
  'waiting_approval',
  'completed',
  'failed',
  'diverged',
  'pending',
  'skipped',
]

function TraceCanvas({ definition, steps, trail, loadStep, live, onReplay }: RunTraceProps) {
  const [selected, setSelected] = useState<string | null>(null)
  const [follow, setFollow] = useState(true)
  /* Empty means "show everything" rather than "show nothing" — an operator
     unticking the last box wants the filter off, not an empty canvas. */
  const [only, setOnly] = useState<ReadonlySet<StepPhase>>(() => new Set())
  const flow = useReactFlow()
  const narrow = useNarrow()

  const byNode = useMemo(() => new Map(steps.map((s) => [s.node, s])), [steps])

  /* The definition a run executed may never have had positions — it could have
     been pushed from a file somebody wrote by hand. The trace still has to be
     a diagram, so it is laid out for drawing; nothing here writes back, and a
     definition that did arrive with positions keeps exactly the ones an
     auditor was shown. */
  const drawn = useMemo(() => place(definition), [definition])

  const nodes: Node[] = useMemo(
    () =>
      drawn.nodes.map((n) => ({
        id: n.id,
        type: 'trace',
        position: { x: n.x, y: n.y },
        selected: n.id === selected,
        draggable: false,
        data: {
          kind: n.kind,
          dimmed: only.size > 0 && !only.has(byNode.get(n.id)?.phase ?? 'skipped'),
          step:
            byNode.get(n.id) ??
            ({
              node: n.id,
              phase: 'skipped',
              startedAt: null,
              endedAt: null,
              durationMs: null,
              seqs: [],
              eventHash: null,
            } satisfies StepState),
        } satisfies TraceData,
      })),
    [drawn, byNode, selected, only],
  )

  const edges: Edge[] = useMemo(
    () =>
      definition.edges.map((e) => {
        const active = trail.active.has(e.id)
        const taken = trail.traversed.has(e.id)
        return {
          id: e.id,
          source: e.source,
          target: e.target,
          label: e.label,
          type: 'smoothstep',
          animated: active,
          style: {
            stroke: active || taken ? 'var(--color-copper)' : 'var(--color-rule)',
            strokeWidth: active ? 1.6 : taken ? 1.4 : 1,
            strokeDasharray: active ? '5 4' : undefined,
            opacity: active || taken ? 1 : 0.35,
          },
          labelStyle: { fill: 'var(--color-bone-faint)', fontSize: 10 },
        }
      }),
    [definition, trail],
  )

  /* Auto-follow. While a run is live the reader should not have to chase the
     frontier around the canvas — but they must be able to stop it, because
     nothing is more annoying than a viewport that moves while you read. */
  const running = steps.find((s) => s.phase === 'running' || s.phase === 'waiting_approval')
  // biome-ignore lint/correctness/useExhaustiveDependencies: `running?.node` on purpose — depending on `running` itself re-centres on every steps update, which is the moving viewport this feature exists to avoid
  useEffect(() => {
    if (!live || !follow || !running) return
    const node = drawn.nodes.find((n) => n.id === running.node)
    if (node) flow.setCenter(node.x + 110, node.y + 40, { zoom: 1, duration: 400 })
  }, [live, follow, running?.node, drawn, flow])

  const counts = useMemo(() => {
    const out = new Map<StepPhase, number>()
    for (const n of definition.nodes) {
      const phase = byNode.get(n.id)?.phase ?? 'skipped'
      out.set(phase, (out.get(phase) ?? 0) + 1)
    }
    return out
  }, [definition, byNode])

  return (
    <div className="grid grid-cols-1 lg:grid-cols-[minmax(0,1fr)_360px] border border-rule">
      <div className="lg:col-span-2 border-b border-rule px-4 py-3 flex flex-wrap items-center gap-x-5 gap-y-2">
        <span className="app-label text-bone-faint">{m.trace_filter()}</span>
        {FILTERABLE.filter((phase) => (counts.get(phase) ?? 0) > 0).map((phase) => (
          <label key={phase} className="app-micro text-bone-dim flex items-center gap-2">
            <input
              type="checkbox"
              checked={only.has(phase)}
              onChange={(e) =>
                setOnly((prev) => {
                  const next = new Set(prev)
                  if (e.target.checked) next.add(phase)
                  else next.delete(phase)
                  return next
                })
              }
              className="size-3.5 accent-copper"
            />
            {PHASE_LABEL[phase]()}
            <span className="text-bone-faint">{counts.get(phase)}</span>
          </label>
        ))}
        {only.size > 0 && (
          <Btn size="sm" variant="quiet" onClick={() => setOnly(new Set())}>
            {m.common_clear_filters()}
          </Btn>
        )}
        <span className="app-micro text-bone-faint basis-full">{m.trace_filter_hint()}</span>
      </div>
      <div className="relative min-h-[280px] lg:min-h-[520px] bg-ink">
        <ReactFlow
          nodes={nodes}
          edges={edges}
          nodeTypes={nodeTypes}
          onNodeClick={(_, node) => setSelected(node.id)}
          onPaneClick={() => setSelected(null)}
          nodesConnectable={false}
          nodesDraggable={false}
          edgesFocusable={false}
          fitView
          fitViewOptions={{ padding: 0.2, maxZoom: 0.9 }}
          minZoom={0.15}
          preventScrolling={!narrow}
          zoomOnScroll={!narrow}
          proOptions={{ hideAttribution: true }}
          colorMode="dark"
        >
          <Background variant={BackgroundVariant.Dots} gap={22} size={1} color="#2b3a52" />
          <Controls showInteractive={false} />
        </ReactFlow>

        {live && (
          <div className="absolute right-3 top-3">
            <Btn
              size="sm"
              variant={follow ? 'primary' : 'quiet'}
              aria-pressed={follow}
              onClick={() => setFollow((v) => !v)}
            >
              <Crosshair className="size-3.5" />
              {m.trace_follow()}
            </Btn>
          </div>
        )}

        <Legend />
      </div>

      <StepInspector
        node={selected}
        defNode={selected ? (definition.nodes.find((n) => n.id === selected) ?? null) : null}
        step={selected ? (byNode.get(selected) ?? null) : null}
        loadStep={loadStep}
        onReplay={onReplay}
        onClose={() => setSelected(null)}
      />
    </div>
  )
}

function Legend() {
  return (
    <ul className="absolute left-3 bottom-3 flex flex-wrap gap-x-4 gap-y-1 pointer-events-none">
      {(
        [
          ['completed', 'bg-rule-strong'],
          ['running', 'bg-copper'],
          ['waiting_approval', 'bg-copper/50'],
          ['failed', 'bg-vermillion'],
          ['skipped', 'bg-rule opacity-40'],
        ] as const
      ).map(([phase, swatch]) => (
        <li key={phase} className="app-micro text-bone-faint flex items-center gap-1.5">
          <span className={cn('w-3 h-0.5', swatch)} aria-hidden="true" />
          {PHASE_LABEL[phase]()}
        </li>
      ))}
    </ul>
  )
}

/* ------------------------------------------------------------- inspector */

function StepInspector({
  node,
  defNode,
  step,
  loadStep,
  onClose,
  onReplay,
}: {
  node: string | null
  /** The node as the definition declared it — the config the run executed. */
  defNode: DefNode | null
  step: StepState | null
  loadStep: (node: string) => Promise<StepDetail>
  onClose: () => void
  onReplay?: (fromSeq: number) => void
}) {
  const locale = getLocale()
  const [detail, setDetail] = useState<StepDetail | null>(null)
  const [loading, setLoading] = useState(false)

  useEffect(() => {
    if (!node) {
      setDetail(null)
      return
    }
    let live = true
    setLoading(true)
    setDetail(null)
    loadStep(node)
      .then((d) => live && setDetail(d))
      .finally(() => live && setLoading(false))
    return () => {
      live = false
    }
  }, [node, loadStep])

  if (!node || !step) {
    return (
      <aside className="hidden lg:flex items-center justify-center border-l border-rule bg-ink-deep p-8">
        <p className="app-micro text-bone-faint text-center max-w-[26ch]">{m.trace_pick_hint()}</p>
      </aside>
    )
  }

  return (
    <aside className="border-t lg:border-t-0 lg:border-l border-rule bg-ink-deep flex flex-col min-h-0 max-h-[70vh] lg:max-h-none overflow-auto">
      <header className="flex items-center gap-3 border-b border-rule px-4 py-3 sticky top-0 bg-ink-deep">
        <span className="app-data text-bone truncate">{node}</span>
        <Stamp
          tone={
            step.phase === 'failed' || step.phase === 'diverged'
              ? 'bad'
              : step.phase === 'completed'
                ? 'ok'
                : 'wait'
          }
        >
          {PHASE_LABEL[step.phase]()}
        </Stamp>
        <button
          type="button"
          onClick={onClose}
          aria-label={m.common_close()}
          className="ml-auto text-bone-faint hover:text-copper transition-colors"
        >
          <X className="size-4" />
        </button>
      </header>

      {/* A step nobody reached has no chain position to resume from, so there
          is nothing here to press. */}
      {onReplay && step.seqs.length > 0 && (
        <div className="px-4 pt-4">
          <button
            type="button"
            onClick={() => onReplay(step.seqs[0])}
            className="app-micro text-bone-faint hover:text-copper transition-colors"
          >
            {m.run_replay_here()}
          </button>
        </div>
      )}

      <dl className="grid grid-cols-2 gap-x-4 gap-y-4 px-4 py-4 border-b border-rule">
        <Fact label={m.trace_started()}>
          {step.startedAt ? absolute(step.startedAt, locale) : '—'}
        </Fact>
        <Fact label={m.common_duration()}>{duration(step.durationMs, locale)}</Fact>
        <Fact label={m.trace_seqs()}>
          {step.seqs.length ? `${step.seqs[0]}–${step.seqs[step.seqs.length - 1]}` : '—'}
        </Fact>
        <Fact label={m.common_chain_hash()}>
          {step.eventHash ? (
            <Hash value={step.eventHash} tone={step.phase === 'diverged' ? 'bad' : 'default'} />
          ) : (
            '—'
          )}
        </Fact>
      </dl>

      {/* The configuration comes from the definition this run executed, not
          from the current draft — which is the whole reason a trace renders an
          old graph rather than today's one. */}
      {defNode && (
        <section className="border-b border-rule">
          <p className="app-label text-bone-faint px-4 pt-4">{m.logs_node_type()}</p>
          <p className="px-4 mt-1.5 text-bone">{SPEC.get(defNode.kind)?.label() ?? defNode.kind}</p>
          <p className="px-4 app-micro text-bone-faint mt-0.5">{defNode.kind}</p>

          {Object.keys(defNode.config).length > 0 && (
            <div className="px-4 py-4">
              <p className="app-label text-bone-faint mb-3">{m.logs_config()}</p>
              <ConfigList node={defNode} />

              {/* The raw form stays one click away: the labelled list is for
                  reading, the JSON is what the definition actually holds. */}
              <details className="mt-4">
                <summary className="app-micro text-bone-faint hover:text-copper transition-colors">
                  {m.config_raw()}
                </summary>
                <div className="mt-2">
                  <Code
                    code={JSON.stringify(defNode.config, null, 2)}
                    lang="json"
                    className="app-data"
                  />
                </div>
              </details>
            </div>
          )}
        </section>
      )}

      {loading && <p className="app-micro text-bone-faint px-4 py-4">{m.trace_loading()}</p>}

      {detail && (
        <>
          <Payload title={m.trace_input()} value={detail.input} />
          <Payload title={m.trace_output()} value={detail.output} />
          <section className="px-4 py-4">
            <p className="app-label text-bone-faint mb-3">{m.trace_events()}</p>
            <ol>
              {detail.events.map((ev) => (
                <li
                  key={ev.seq}
                  className="border-b border-rule last:border-b-0 py-2 flex items-baseline gap-3"
                >
                  <span className="app-data text-bone-faint w-10 shrink-0">{ev.seq}</span>
                  <span
                    className={cn(
                      'app-data truncate',
                      ev.recomputedHash ? 'text-vermillion' : 'text-bone',
                    )}
                  >
                    {ev.type}
                  </span>
                  <span className="ml-auto shrink-0">
                    <Hash value={ev.eventHash} tone={ev.recomputedHash ? 'bad' : 'default'} />
                  </span>
                </li>
              ))}
            </ol>
          </section>
        </>
      )}
    </aside>
  )
}

function Fact({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <div className="min-w-0">
      <dt className="app-label text-bone-faint">{label}</dt>
      <dd className="app-data text-bone mt-1.5 truncate">{children}</dd>
    </div>
  )
}

/** A payload, collapsed by default and copyable whole. */
function Payload({ title, value }: { title: string; value: Record<string, unknown> | null }) {
  const [open, setOpen] = useState(false)
  const [copied, setCopied] = useState(false)

  if (!value) return null
  const json = JSON.stringify(value, null, 2)

  return (
    <section className="border-b border-rule">
      <div className="flex items-center">
        <button
          type="button"
          onClick={() => setOpen((v) => !v)}
          aria-expanded={open}
          className="app-label text-bone-faint hover:text-copper transition-colors flex items-center gap-2 px-4 py-3 flex-1 text-left"
        >
          <ChevronRight className={cn('size-3.5 transition-transform', open && 'rotate-90')} />
          {title}
          <span className="app-micro text-bone-faint ml-auto">{Object.keys(value).length}</span>
        </button>
        <button
          type="button"
          className="px-4 py-3 text-bone-faint hover:text-copper transition-colors"
          aria-label={m.common_copy()}
          onClick={() => {
            void navigator.clipboard.writeText(json)
            setCopied(true)
            setTimeout(() => setCopied(false), 1400)
          }}
        >
          {copied ? <Check className="size-3.5 text-copper" /> : <Copy className="size-3.5" />}
        </button>
      </div>
      {open && (
        <div className="px-4 pb-4">
          <Code code={json} lang="json" className="app-data" />
        </div>
      )}
    </section>
  )
}
