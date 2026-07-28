import { useEffect, useMemo, useState } from 'react'
import {
  Background,
  BackgroundVariant,
  Controls,
  Handle,
  Position,
  ReactFlow,
  ReactFlowProvider,
  useReactFlow,
  type Edge,
  type Node,
  type NodeProps,
} from '@xyflow/react'
import '@xyflow/react/dist/style.css'
import { Check, ChevronRight, Copy, Crosshair, X } from 'lucide-react'
import { Btn, Hash, Stamp } from './ui'
import { Code } from './code'
import { SPEC } from './flow/node-kinds'
import { absolute, duration } from '#/lib/format'
import { m } from '#/paraglide/messages'
import { getLocale } from '#/paraglide/runtime'
import { cn } from '#/lib/utils'
import { useNarrow } from '#/lib/use-narrow'
import type { StepDetail, StepPhase, StepState, WorkflowDefinition } from '#/lib/api/types'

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
}

const PHASE_RING: Record<StepPhase, string> = {
  pending: 'border-rule opacity-40',
  running: 'border-copper trace-pulse',
  completed: 'border-rule-strong',
  failed: 'border-vermillion bg-vermillion/12',
  skipped: 'border-rule opacity-25',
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
}

function TraceNode({ id, data, selected }: NodeProps) {
  const { kind, step } = data as TraceData
  const spec = SPEC.get(kind as never)
  const locale = getLocale()
  const Icon = spec?.icon

  return (
    <div
      className={cn(
        'relative w-[220px] border bg-ink-raised transition-colors duration-150',
        PHASE_RING[step.phase],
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

function TraceCanvas({ definition, steps, trail, loadStep, live }: RunTraceProps) {
  const [selected, setSelected] = useState<string | null>(null)
  const [follow, setFollow] = useState(true)
  const flow = useReactFlow()
  const narrow = useNarrow()

  const byNode = useMemo(() => new Map(steps.map((s) => [s.node, s])), [steps])

  const nodes: Node[] = useMemo(
    () =>
      definition.nodes.map((n) => ({
        id: n.id,
        type: 'trace',
        position: { x: n.x, y: n.y },
        selected: n.id === selected,
        draggable: false,
        data: {
          kind: n.kind,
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
    [definition, byNode, selected],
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
  useEffect(() => {
    if (!live || !follow || !running) return
    const node = definition.nodes.find((n) => n.id === running.node)
    if (node) flow.setCenter(node.x + 110, node.y + 40, { zoom: 1, duration: 400 })
  }, [live, follow, running?.node, definition, flow])

  return (
    <div className="grid grid-cols-1 lg:grid-cols-[minmax(0,1fr)_360px] border border-rule">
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
        step={selected ? (byNode.get(selected) ?? null) : null}
        loadStep={loadStep}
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
  step,
  loadStep,
  onClose,
}: {
  node: string | null
  step: StepState | null
  loadStep: (node: string) => Promise<StepDetail>
  onClose: () => void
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
                    className={cn('app-data truncate', ev.recomputedHash ? 'text-vermillion' : 'text-bone')}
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
          {copied ? <Check className="size-3.5 text-verdigris" /> : <Copy className="size-3.5" />}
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
