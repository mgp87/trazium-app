import { Handle, Position, type NodeProps } from '@xyflow/react'
import { AlertTriangle } from 'lucide-react'
import { cn } from '#/lib/utils'
import { FAMILY_RULE, FAMILY_TEXT, SPEC } from './node-kinds'
import type { NodeKind } from '#/lib/api/types'

export interface DefNodeData extends Record<string, unknown> {
  kind: NodeKind
  config: Record<string, unknown>
  /** Set when validation flagged this node. */
  problem?: string
  /** Set while the run console is walking the graph; absent when editing. */
  phase?: 'pending' | 'running' | 'completed' | 'skipped'
}

const PHASE_RING: Record<NonNullable<DefNodeData['phase']>, string> = {
  pending: 'border-rule opacity-40',
  running: 'border-copper bg-copper/10',
  completed: 'border-verdigris/60',
  skipped: 'border-rule opacity-25',
}

/* A node is a record block, not a card: square, hairline-ruled, flat, with a
   family-coloured rule across its head. */
export function DefinitionNode({ id, data, selected }: NodeProps) {
  const { kind, config, problem, phase } = data as DefNodeData
  const spec = SPEC.get(kind)
  if (!spec) return null

  const Icon = spec.icon
  const summary = spec.summaryKey ? config[spec.summaryKey] : undefined
  const outputs = spec.outputs ?? [null]

  return (
    <div
      className={cn(
        'relative w-[228px] border bg-ink-raised transition-colors duration-150',
        /* Run state outranks validation while the console is walking: what the
           reader is asking then is "where is it", not "is it valid". */
        phase
          ? PHASE_RING[phase]
          : problem
            ? 'border-vermillion'
            : selected
              ? 'border-copper bg-copper/8'
              : 'border-rule hover:border-rule-strong',
        selected && 'border-copper opacity-100',
      )}
      /* The native tooltip is the touch-safe path here: a node lives inside a
         pannable, zoomable canvas, and a positioned popover would be clipped
         by the viewport transform. */
      title={problem ?? `${spec.label()} · ${id}`}
    >
      {phase === 'running' && (
        <span
          className="absolute -inset-px border border-copper animate-pulse"
          aria-hidden="true"
        />
      )}
      <span className={cn('absolute inset-x-0 top-0 h-0.5', FAMILY_RULE[spec.family])} />

      {spec.hasInput !== false && (
        <Handle type="target" position={Position.Left} id="in" />
      )}

      <div className="px-3 pt-3 pb-2.5">
        <p className="flex items-center gap-2">
          <Icon className={cn('size-3.5 shrink-0', FAMILY_TEXT[spec.family])} strokeWidth={1.7} />
          <span className={cn('app-label truncate', FAMILY_TEXT[spec.family])}>
            {spec.label()}
          </span>
          {problem && (
            <AlertTriangle
              className="size-3.5 text-vermillion ml-auto shrink-0"
              role="img"
              aria-label={problem}
            />
          )}
        </p>

        <p className="app-data text-bone mt-2 truncate">{id}</p>

        {summary !== undefined && summary !== '' && (
          <p className="app-micro text-bone-faint mt-1 truncate font-mono">{String(summary)}</p>
        )}

        {/* The problem in words, on the node. Hunting for which of nine boxes
            the "1 problem" refers to is the thing this replaces. */}
        {problem && (
          <p className="app-micro text-vermillion mt-2 leading-snug border-t border-vermillion/40 pt-2">
            {problem}
          </p>
        )}
      </div>

      {outputs.map((label, i) => (
        <Handle
          key={label ?? 'out'}
          type="source"
          position={Position.Right}
          id={label ?? 'out'}
          style={
            outputs.length > 1
              ? { top: `${((i + 1) / (outputs.length + 1)) * 100}%` }
              : undefined
          }
        />
      ))}

      {/* Branch outputs are named on the node, so the YAML and the canvas agree. */}
      {outputs.length > 1 && (
        <div className="absolute -right-1 inset-y-0 pointer-events-none">
          {outputs.map((label, i) => (
            <span
              key={label}
              className="app-micro text-bone-faint absolute translate-x-full pl-2 -translate-y-1/2 whitespace-nowrap"
              style={{ top: `${((i + 1) / (outputs.length + 1)) * 100}%` }}
            >
              {label}
            </span>
          ))}
        </div>
      )}
    </div>
  )
}

export const nodeTypes = { definition: DefinitionNode }
