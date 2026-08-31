import { ArrowRight, Minus, Move, Plus, X } from 'lucide-react'
import { Btn, Hash } from '#/components/ui'
import type { WorkflowDefinition } from '#/lib/api/types'
import { type Change, diff } from '#/lib/diff'
import { cn } from '#/lib/utils'
import { m } from '#/paraglide/messages'

/* What changed between a stored version and what is on the canvas.

   The question this answers is the one asked in front of a deploy button:
   "what am I actually about to change?". So it compares against the canvas
   rather than against another stored version — the canvas is the thing that is
   about to become a version, and it may not be saved yet.

   Structural, from `lib/diff`, which is the same comparison `trazium diff`
   makes. A reviewer reading the pull request and the author looking at the
   screen should be told the same story about the same two hashes; two
   implementations of "what changed" is two answers, and one of them is
   eventually wrong. */

export function DiffPane({
  base,
  baseHash,
  current,
  currentHash,
  dirty,
  onClear,
}: {
  /** The stored version being compared from, or null while it loads. */
  base: WorkflowDefinition | null
  baseHash: string
  current: WorkflowDefinition
  currentHash: string
  /** The canvas has edits that are not a version yet. */
  dirty: boolean
  onClear: () => void
}) {
  const changes = base ? diff(base, current) : []
  const same = baseHash === currentHash

  return (
    <section className="border-b border-copper-deep bg-copper/4">
      <div className="flex items-baseline gap-3 flex-wrap px-4 py-3">
        <p className="app-label text-copper">{m.editor_diff_title()}</p>
        <Hash value={baseHash} />
        <ArrowRight className="size-3 text-bone-faint shrink-0 self-center" aria-hidden="true" />
        <span className="app-micro text-bone-dim">{m.editor_diff_against()}</span>
        <Btn size="sm" variant="ghost" className="ml-auto" onClick={onClear}>
          <X className="size-3.5" />
          {m.editor_diff_clear()}
        </Btn>
      </div>

      {!base ? (
        <p className="app-micro text-bone-faint px-4 pb-4">{m.editor_diff_loading()}</p>
      ) : same ? (
        <p className="app-micro text-bone-dim px-4 pb-4">{m.editor_diff_identical()}</p>
      ) : (
        <>
          <p className="app-micro text-bone-faint px-4 pb-2">
            {changes.length === 1
              ? m.editor_diff_count_one()
              : m.editor_diff_count({ n: changes.length })}
            {/* Unsaved work is a different claim from a version-to-version
                comparison, and somebody about to deploy should not have to
                infer which one they are reading. */}
            {dirty && <span className="text-copper"> — {m.editor_diff_dirty()}</span>}
          </p>

          {/* Different hashes and nothing to show means this does not
              understand the change, which is worth saying out loud: an empty
              list would read as "nothing changed". */}
          {changes.length === 0 ? (
            <p className="app-micro text-vermillion px-4 pb-4">{m.editor_diff_unnamed()}</p>
          ) : (
            <ul className="pb-2">
              {changes.map((change) => (
                <li key={keyOf(change)} className="px-4 py-1">
                  <Line change={change} />
                </li>
              ))}
            </ul>
          )}
        </>
      )}
    </section>
  )
}

function keyOf(change: Change): string {
  switch (change.at) {
    case 'node':
      return `n:${change.how}:${change.id}`
    case 'config':
      return `c:${change.id}.${change.key}`
    case 'edge':
      return `e:${change.how}:${change.from}>${change.to}:${change.label ?? ''}`
    default:
      return 'unnamed'
  }
}

/* One change, one line. The mark carries the direction — added, removed,
   altered — so the colour is reinforcement rather than the only signal; a
   red line and a green line are the same line to a good share of readers. */
function Line({ change }: { change: Change }) {
  if (change.at === 'unnamed') {
    return <span className="app-micro text-vermillion">{m.editor_diff_unnamed()}</span>
  }

  if (change.at === 'edge') {
    const added = change.how === 'added'
    return (
      <span className="app-micro flex items-baseline gap-2 flex-wrap">
        <Mark tone={added ? 'good' : 'bad'} />
        <span className={added ? 'text-verdigris' : 'text-vermillion'}>
          {added ? m.editor_diff_edge_added() : m.editor_diff_edge_removed()}
        </span>
        <code className="text-bone-dim">
          {change.from} {'->'} {change.to}
        </code>
        {change.label && <code className="text-copper">[{change.label}]</code>}
      </span>
    )
  }

  if (change.at === 'config') {
    return (
      <span className="app-micro flex items-baseline gap-2 flex-wrap">
        <Mark tone="edit" />
        <code className="text-bone">
          {change.id}.{change.key}
        </code>
        <Value text={change.from} />
        <ArrowRight className="size-3 text-bone-faint shrink-0 self-center" aria-hidden="true" />
        <Value text={change.to} />
      </span>
    )
  }

  switch (change.how) {
    case 'added':
    case 'removed': {
      const added = change.how === 'added'
      return (
        <span className="app-micro flex items-baseline gap-2 flex-wrap">
          <Mark tone={added ? 'good' : 'bad'} />
          <code className="text-bone">{change.id}</code>
          <span className={added ? 'text-verdigris' : 'text-vermillion'}>
            {added ? m.editor_diff_node_added() : m.editor_diff_node_removed()}
          </span>
          <code className="text-bone-faint">{change.kind}</code>
        </span>
      )
    }
    case 'retyped':
      return (
        <span className="app-micro flex items-baseline gap-2 flex-wrap">
          <Mark tone="edit" />
          <code className="text-bone">{change.id}</code>
          <span className="text-bone-dim">{m.editor_diff_node_retyped()}</span>
          <code className="text-bone-faint">{change.from}</code>
          <ArrowRight className="size-3 text-bone-faint shrink-0 self-center" aria-hidden="true" />
          <code className="text-bone-dim">{change.to}</code>
        </span>
      )
    default:
      /* A move is dimmer than the rest on purpose. Autolayout moves every node
         at once, and a screen where the real change looks exactly like eleven
         nudges is a screen that hid it. */
      return (
        <span className="app-micro flex items-baseline gap-2 text-bone-faint">
          <Move className="size-3 shrink-0 self-center" aria-hidden="true" />
          <code>{change.id}</code>
          <span>
            {change.how === 'placed'
              ? m.editor_diff_node_placed()
              : change.how === 'unplaced'
                ? m.editor_diff_node_unplaced()
                : m.editor_diff_node_moved()}
          </span>
        </span>
      )
  }
}

function Mark({ tone }: { tone: 'good' | 'bad' | 'edit' }) {
  const className = 'size-3 shrink-0 self-center'
  if (tone === 'good')
    return <Plus className={cn(className, 'text-verdigris')} aria-hidden="true" />
  if (tone === 'bad')
    return <Minus className={cn(className, 'text-vermillion')} aria-hidden="true" />
  return (
    <span className="app-micro text-copper w-3 text-center shrink-0" aria-hidden="true">
      ~
    </span>
  )
}

/* A setting with no value on one side is not a setting whose value is empty.
   Saying "not set" costs a word and prevents somebody reading a blank as a
   deliberate empty string. */
function Value({ text }: { text: string | null }) {
  if (text === null) return <span className="text-bone-faint italic">{m.editor_diff_absent()}</span>
  if (text === '') return <span className="text-bone-faint italic">""</span>
  return <code className="text-bone-dim break-all">{text}</code>
}
