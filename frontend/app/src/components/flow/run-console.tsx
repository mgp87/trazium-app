import {
  ChevronsLeft,
  ChevronsRight,
  History,
  Pause,
  Play,
  RotateCcw,
  SkipBack,
  SkipForward,
} from 'lucide-react'
import { useCallback, useEffect, useMemo, useState } from 'react'
import { Btn, Field, Select, Stamp } from '#/components/ui'
import type { Run, StepPhase, WorkflowDefinition } from '#/lib/api/types'
import { cn } from '#/lib/utils'
import { m } from '#/paraglide/messages'
import { SPEC } from './node-kinds'

/* The run console — play, and then walk back.

   Executing a draft is a rehearsal, not a run: nothing is written to the
   ledger, no ref moves, and the panel says so. What it does give you is the
   order the graph actually takes and a cursor you can drag through it, so
   "which branch does this take" stops being a question you answer by reading
   YAML.

   Time travel is the cursor, not a recording. Every phase on the canvas is
   derived from one integer, which is why stepping back is free and why the
   canvas can never show a state the order does not contain. */

/** The four states a rehearsal can produce. A draft cannot fail or diverge:
    nothing is written, so there is no chain to break. */
export type Phase = Extract<StepPhase, 'pending' | 'running' | 'completed' | 'skipped'>

/** Depth-first from the trigger, in edge order, visiting each node once. */
export function executionOrder(def: WorkflowDefinition): string[] {
  const trigger = def.nodes.find((n) => n.kind.startsWith('trigger.'))
  if (!trigger) return []
  const out = new Map<string, string[]>()
  for (const e of def.edges) out.set(e.source, [...(out.get(e.source) ?? []), e.target])

  const order: string[] = []
  const seen = new Set<string>()
  const walk = (id: string) => {
    if (seen.has(id)) return
    seen.add(id)
    order.push(id)
    for (const next of out.get(id) ?? []) walk(next)
  }
  walk(trigger.id)
  return order
}

export interface Simulation {
  order: string[]
  /** How many steps have completed. 0 is "not started", order.length is "done". */
  cursor: number
  playing: boolean
  phaseFor: (nodeId: string) => Phase
  /** Edge ids the cursor has crossed, for the trail. */
  traversed: Set<string>
  play: () => void
  pause: () => void
  reset: () => void
  seek: (to: number) => void
  step: (delta: number) => void
}

export function useSimulation(def: WorkflowDefinition, speedMs = 700): Simulation {
  const order = useMemo(() => executionOrder(def), [def])
  const [cursor, setCursor] = useState(0)
  const [playing, setPlaying] = useState(false)

  /* A definition change invalidates the walk that was on screen. The order
     array is the dependency on purpose — it is memoised on `def`, so this runs
     when the graph changes and not when the cursor moves. */
  // biome-ignore lint/correctness/useExhaustiveDependencies: order is the signal
  useEffect(() => {
    setCursor(0)
    setPlaying(false)
  }, [order])

  useEffect(() => {
    if (!playing) return
    if (cursor >= order.length) {
      setPlaying(false)
      return
    }
    const t = setTimeout(() => setCursor((c) => c + 1), speedMs)
    return () => clearTimeout(t)
  }, [playing, cursor, order.length, speedMs])

  const seek = useCallback(
    (to: number) => {
      setPlaying(false)
      setCursor(Math.max(0, Math.min(order.length, to)))
    },
    [order.length],
  )

  const phaseFor = useCallback(
    (nodeId: string): Phase => {
      const at = order.indexOf(nodeId)
      if (at === -1) return 'skipped'
      if (at < cursor) return 'completed'
      if (at === cursor && cursor < order.length) return 'running'
      return 'pending'
    },
    [order, cursor],
  )

  const traversed = useMemo(() => {
    const reached = new Set(order.slice(0, cursor))
    return new Set(
      def.edges.filter((e) => reached.has(e.source) && reached.has(e.target)).map((e) => e.id),
    )
  }, [def.edges, order, cursor])

  return {
    order,
    cursor,
    playing,
    phaseFor,
    traversed,
    play: () => setPlaying(true),
    pause: () => setPlaying(false),
    reset: () => seek(0),
    seek,
    step: (delta: number) => seek(cursor + delta),
  }
}

/* -------------------------------------------------------------- console */

export function RunConsole({
  def,
  sim,
  runs,
  replayOf,
  onReplayOf,
  selectedId,
  onSelect,
}: {
  def: WorkflowDefinition
  sim: Simulation
  /** Past runs of this workflow, offered as replay sources. */
  runs: Run[]
  replayOf: string | null
  onReplayOf: (runId: string | null) => void
  selectedId: string | null
  onSelect: (nodeId: string) => void
}) {
  const replay = runs.find((r) => r.id === replayOf) ?? null
  const done = sim.cursor >= sim.order.length && sim.order.length > 0

  if (sim.order.length === 0) {
    return (
      <div className="p-5">
        <p className="text-bone-faint max-w-[38ch]">{m.run_console_no_trigger()}</p>
      </div>
    )
  }

  return (
    <div className="flex flex-col min-h-0">
      <div className="px-4 py-3 border-b border-rule grid gap-3">
        <p className="app-micro text-bone-faint max-w-[44ch]">{m.run_console_hint()}</p>

        <div className="flex flex-wrap items-center gap-2">
          <Btn size="sm" variant="quiet" onClick={sim.reset} aria-label={m.run_console_reset()}>
            <RotateCcw className="size-3.5" />
          </Btn>
          <Btn
            size="sm"
            variant="quiet"
            onClick={() => sim.step(-1)}
            disabled={sim.cursor === 0}
            aria-label={m.run_console_back()}
          >
            <SkipBack className="size-3.5" />
          </Btn>
          <Btn
            size="sm"
            variant="primary"
            onClick={sim.playing ? sim.pause : sim.play}
            disabled={done}
          >
            {sim.playing ? <Pause className="size-3.5" /> : <Play className="size-3.5" />}
            {sim.playing ? m.run_console_pause() : m.run_console_play()}
          </Btn>
          <Btn
            size="sm"
            variant="quiet"
            onClick={() => sim.step(1)}
            disabled={done}
            aria-label={m.run_console_forward()}
          >
            <SkipForward className="size-3.5" />
          </Btn>
          <span className="app-data text-bone-faint ml-auto">
            {sim.cursor}/{sim.order.length}
          </span>
        </div>

        {/* The scrubber is the time machine: one integer, dragged. */}
        <label className="block">
          <span className="sr-only">{m.run_console_scrub()}</span>
          <input
            type="range"
            min={0}
            max={sim.order.length}
            value={sim.cursor}
            onChange={(e) => sim.seek(Number(e.target.value))}
            className="w-full accent-copper cursor-pointer"
          />
        </label>

        <span className="flex items-center gap-2">
          <ChevronsLeft className="size-3.5 text-bone-faint" />
          <span className="app-micro text-bone-faint flex-1">
            {done ? m.run_console_done() : m.run_console_at({ node: sim.order[sim.cursor] ?? '—' })}
          </span>
          <ChevronsRight className="size-3.5 text-bone-faint" />
        </span>
      </div>

      {/* ------------------------------------------------------- replay */}
      <div className="px-4 py-4 border-b border-rule grid gap-3">
        <Field label={m.run_console_replay()} hint={m.run_console_replay_hint()}>
          <Select
            value={replayOf ?? ''}
            onChange={(e) => onReplayOf(e.target.value || null)}
            className="w-full normal-case tracking-normal"
          >
            <option value="">{m.run_console_replay_none()}</option>
            {runs.slice(0, 20).map((r) => (
              <option key={r.id} value={r.id}>
                {r.id.slice(0, 8)} · {r.env} · {r.state}
              </option>
            ))}
          </Select>
        </Field>

        {replay && (
          <p className="app-micro text-copper flex items-start gap-2 max-w-[44ch]">
            <History className="size-3.5 shrink-0 mt-px" />
            {m.run_console_replay_active({
              hash: replay.defHash,
              id: replay.id.slice(0, 8),
            })}
          </p>
        )}
      </div>

      {/* --------------------------------------------------------- steps */}
      <ol className="flex-1 overflow-y-auto min-h-0">
        {sim.order.map((nodeId, i) => {
          const node = def.nodes.find((n) => n.id === nodeId)
          const spec = node ? SPEC.get(node.kind) : undefined
          const phase = sim.phaseFor(nodeId)
          return (
            <li key={nodeId} className="border-b border-rule last:border-b-0">
              <button
                type="button"
                onClick={() => {
                  sim.seek(i)
                  onSelect(nodeId)
                }}
                className={cn(
                  'w-full text-left px-4 py-3 flex items-center gap-3 transition-colors',
                  selectedId === nodeId ? 'bg-copper/8' : 'hover:bg-rule/40',
                  phase === 'pending' && 'opacity-45',
                )}
              >
                <span className="app-data text-bone-faint w-6 shrink-0">{i + 1}</span>
                <span className="min-w-0 flex-1">
                  <span className="app-data text-bone block truncate">{nodeId}</span>
                  {/* The type in words, not the dotted key — the key is in the
                      inspector for anyone who needs to grep for it. */}
                  <span className="app-micro text-bone-faint block truncate">
                    {spec?.label() ?? node?.kind ?? '—'}
                  </span>
                </span>
                {phase === 'running' && <Stamp tone="wait">{m.trace_running()}</Stamp>}
                {phase === 'completed' && <Stamp tone="ok">{m.trace_completed()}</Stamp>}
              </button>
            </li>
          )
        })}
      </ol>
    </div>
  )
}
