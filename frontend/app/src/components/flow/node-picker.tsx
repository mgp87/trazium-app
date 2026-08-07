import { useDebouncedValue } from '@tanstack/react-pacer'
import { useVirtualizer } from '@tanstack/react-virtual'
import { ChevronRight, Search, X } from 'lucide-react'
import { useEffect, useId, useMemo, useRef, useState } from 'react'
import type { NodeFamily, NodeKind } from '#/lib/api/types'
import { cn } from '#/lib/utils'
import { m } from '#/paraglide/messages'
import {
  FAMILIES,
  FAMILY_LABEL,
  FAMILY_TEXT,
  KINDS,
  type KindSpec,
  searchKinds,
} from './node-kinds'

/* One picker, two placements: docked in the editor rail and, on ⌘K or a
   dangling connection, raised into a focused overlay. Finding a node is the
   thing this editor does most, so it is search-first and fully keyboard-driven
   — the grouped list is what you get before you have typed anything. */
export function NodePicker({
  onPick,
  autoFocus = false,
  onDismiss,
  className,
}: {
  onPick: (kind: NodeKind) => void
  autoFocus?: boolean
  onDismiss?: () => void
  className?: string
}) {
  const [query, setQuery] = useState('')
  const [cursor, setCursor] = useState(0)
  /* Every family starts closed: the catalogue is 57 kinds, and the first
     useful view is the eight family names, not a scroll. Search still reaches
     everything without opening anything. Closed families stay out of the
     keyboard order too, so ↓ never lands on a row nobody can see. */
  const [closed, setClosed] = useState<ReadonlySet<NodeFamily>>(() => new Set(FAMILIES))
  const listRef = useRef<HTMLDivElement>(null)
  const inputRef = useRef<HTMLInputElement>(null)
  const listId = useId()
  const optionId = (index: number) => `${listId}-opt-${index}`

  useEffect(() => {
    if (autoFocus) inputRef.current?.focus()
  }, [autoFocus])

  /* The input stays immediate; the ranking runs behind it. Re-scoring 57 kinds
     on every keystroke is work nobody sees the result of. */
  const [debouncedQuery] = useDebouncedValue(query, { wait: 90 })
  const results = useMemo(() => searchKinds(debouncedQuery), [debouncedQuery])
  const searching = debouncedQuery.trim().length > 0

  // Flat order drives the keyboard cursor in both grouped and ranked modes.
  const flat: KindSpec[] = useMemo(
    () =>
      searching
        ? results
        : FAMILIES.filter((f) => !closed.has(f)).flatMap((f) =>
            KINDS.filter((k) => k.family === f),
          ),
    [searching, results, closed],
  )

  // biome-ignore lint/correctness/useExhaustiveDependencies: `debouncedQuery` is the trigger — a new search resets the cursor; the body reads nothing
  useEffect(() => setCursor(0), [debouncedQuery])

  const virtualizer = useVirtualizer({
    count: results.length,
    getScrollElement: () => listRef.current,
    estimateSize: () => 58,
    overscan: 8,
  })

  // biome-ignore lint/correctness/useExhaustiveDependencies: `virtualizer.scrollToIndex` is a fresh function on every render; depending on it would re-scroll the list continuously
  useEffect(() => {
    if (searching) {
      virtualizer.scrollToIndex(cursor, { align: 'auto' })
      return
    }
    listRef.current
      ?.querySelector<HTMLElement>(`[data-index="${cursor}"]`)
      ?.scrollIntoView({ block: 'nearest' })
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [cursor, searching])

  const onKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === 'ArrowDown') {
      e.preventDefault()
      setCursor((c) => Math.min(c + 1, flat.length - 1))
    } else if (e.key === 'ArrowUp') {
      e.preventDefault()
      setCursor((c) => Math.max(c - 1, 0))
    } else if (e.key === 'Enter') {
      e.preventDefault()
      const spec = flat[cursor]
      if (spec) onPick(spec.kind)
    } else if (e.key === 'Escape') {
      onDismiss?.()
    }
  }

  const indexOf = (spec: KindSpec) => flat.indexOf(spec)

  return (
    // biome-ignore lint/a11y/noStaticElementInteractions: keystroke delegation for the input and listbox inside; this wrapper is never focused itself
    <div className={cn('flex flex-col min-h-0', className)} onKeyDown={onKeyDown}>
      <div className="shrink-0 border-b border-rule">
        <div className="flex items-center gap-2 px-4 py-3">
          <Search className="size-4 text-bone-faint shrink-0" />
          <input
            ref={inputRef}
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder={m.editor_search()}
            aria-label={m.editor_search()}
            spellCheck={false}
            role="combobox"
            aria-expanded="true"
            aria-controls={listId}
            aria-autocomplete="list"
            aria-activedescendant={flat[cursor] ? optionId(cursor) : undefined}
            className="w-full bg-transparent text-bone placeholder:text-bone-faint focus:outline-none"
          />
          {onDismiss && (
            <button
              type="button"
              onClick={onDismiss}
              aria-label={m.common_close()}
              className="text-bone-faint hover:text-copper transition-colors"
            >
              <X className="size-4" />
            </button>
          )}
        </div>
        <p className="app-micro text-bone-faint px-4 pb-2.5">{m.editor_search_hint()}</p>
        {/* `<output>` is the element role="status" was standing in for. */}
        <output className="sr-only" aria-live="polite">
          {m.editor_result_count({ count: String(flat.length) })}
        </output>
      </div>

      <div ref={listRef} id={listId} role="listbox" className="flex-1 overflow-y-auto min-h-0">
        {/* Only a search can come up empty. With every family collapsed the
            flat list is empty too, and that must still render the headings. */}
        {searching && flat.length === 0 ? (
          <div className="px-4 py-10 text-center">
            <p className="text-bone">{m.editor_no_results()}</p>
            <p className="app-micro text-bone-faint mt-2 max-w-[38ch] mx-auto">
              {m.editor_no_results_hint()}
            </p>
          </div>
        ) : searching ? (
          /* Ranked results are a flat list that can be the whole catalogue, so
             only the visible rows are mounted. */
          <ul role="none" style={{ height: virtualizer.getTotalSize(), position: 'relative' }}>
            {virtualizer.getVirtualItems().map((item) => {
              const spec = results[item.index]
              return (
                <div
                  key={spec.kind}
                  ref={virtualizer.measureElement}
                  data-index={item.index}
                  style={{
                    position: 'absolute',
                    top: 0,
                    left: 0,
                    width: '100%',
                    transform: `translateY(${item.start}px)`,
                  }}
                >
                  <Row
                    spec={spec}
                    index={indexOf(spec)}
                    active={indexOf(spec) === cursor}
                    onPick={onPick}
                    onHover={setCursor}
                    id={optionId(indexOf(spec))}
                  />
                </div>
              )
            })}
          </ul>
        ) : (
          FAMILIES.map((family) => {
            const items = KINDS.filter((k) => k.family === family)
            if (items.length === 0) return null
            const open = !closed.has(family)
            return (
              <div key={family} className="border-b border-rule last:border-b-0">
                <button
                  type="button"
                  tabIndex={-1}
                  aria-expanded={open}
                  onClick={() =>
                    setClosed((prev) => {
                      const next = new Set(prev)
                      if (!next.delete(family)) next.add(family)
                      return next
                    })
                  }
                  className={cn(
                    'w-full flex items-center gap-2 px-4 pt-3 pb-1.5 text-left transition-colors hover:bg-rule/40',
                    FAMILY_TEXT[family],
                  )}
                >
                  <ChevronRight
                    className={cn('size-3 shrink-0 transition-transform', open && 'rotate-90')}
                    aria-hidden="true"
                  />
                  <span className="app-label">{FAMILY_LABEL[family]()}</span>
                  <span className="app-micro text-bone-faint ml-auto">{items.length}</span>
                </button>
                {open && (
                  <ul role="none" className="pb-2">
                    {items.map((spec) => (
                      <Row
                        key={spec.kind}
                        spec={spec}
                        index={indexOf(spec)}
                        active={indexOf(spec) === cursor}
                        onPick={onPick}
                        onHover={setCursor}
                        id={optionId(indexOf(spec))}
                      />
                    ))}
                  </ul>
                )}
              </div>
            )
          })
        )}
      </div>
    </div>
  )
}

function Row({
  spec,
  index,
  active,
  onPick,
  onHover,
  id,
}: {
  spec: KindSpec
  index: number
  active: boolean
  onPick: (k: NodeKind) => void
  onHover: (i: number) => void
  id: string
}) {
  const Icon = spec.icon
  return (
    <li role="none">
      <button
        type="button"
        id={id}
        role="option"
        aria-selected={active}
        /* Out of the tab order: the input owns focus and drives the cursor
           through aria-activedescendant. 57 tabbable rows would otherwise walk
           straight past the dialog into the page behind it. */
        tabIndex={-1}
        data-index={index}
        onClick={() => onPick(spec.kind)}
        onMouseEnter={() => onHover(index)}
        draggable
        onDragStart={(e) => {
          e.dataTransfer.setData('application/trazium', spec.kind)
          e.dataTransfer.effectAllowed = 'copy'
        }}
        className={cn(
          'w-full text-left px-4 py-2.5 flex items-start gap-3 transition-colors',
          'cursor-grab active:cursor-grabbing',
          active ? 'bg-copper/10 text-bone' : 'text-bone-dim hover:bg-rule/40',
        )}
      >
        <Icon
          className={cn(
            'size-4 shrink-0 mt-0.5',
            active ? 'text-copper' : FAMILY_TEXT[spec.family],
          )}
          strokeWidth={1.7}
        />
        <span className="min-w-0">
          <span className="block truncate">{spec.label()}</span>
          <span className="app-micro text-bone-faint block leading-snug">{spec.blurb()}</span>
        </span>
      </button>
    </li>
  )
}

/** ⌘K overlay. Focus is trapped while it is open and restored when it closes. */
export function NodePickerDialog({
  open,
  onPick,
  onClose,
}: {
  open: boolean
  onPick: (kind: NodeKind) => void
  onClose: () => void
}) {
  const panelRef = useRef<HTMLDivElement>(null)
  const restoreTo = useRef<HTMLElement | null>(null)

  useEffect(() => {
    if (!open) return
    restoreTo.current = document.activeElement as HTMLElement | null

    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== 'Tab') return
      const panel = panelRef.current
      if (!panel) return
      const focusable = panel.querySelectorAll<HTMLElement>(
        'input, button:not([tabindex="-1"]), [href], select, textarea',
      )
      if (focusable.length === 0) return
      const first = focusable[0]
      const last = focusable[focusable.length - 1]
      if (event.shiftKey && document.activeElement === first) {
        event.preventDefault()
        last.focus()
      } else if (!event.shiftKey && document.activeElement === last) {
        event.preventDefault()
        first.focus()
      }
    }

    document.addEventListener('keydown', onKeyDown)
    return () => {
      document.removeEventListener('keydown', onKeyDown)
      restoreTo.current?.focus()
    }
  }, [open])

  if (!open) return null
  return (
    <div className="fixed inset-0 z-50 flex items-start justify-center pt-[4vh] sm:pt-[12vh] px-4">
      {/* Same backdrop as `Modal`: a button, not a click handler on the
          dialog. Escape already closes, so there is nothing here a keyboard
          user cannot reach — and the panel no longer has to stop propagation
          to avoid closing itself. */}
      <button
        type="button"
        tabIndex={-1}
        aria-hidden="true"
        onClick={onClose}
        className="fixed inset-0 bg-ink-deep/80 cursor-default"
      />
      <div
        ref={panelRef}
        role="dialog"
        aria-modal="true"
        aria-label={m.editor_quick_add()}
        className="relative w-full max-w-lg max-h-[80dvh] sm:max-h-[70dvh] bg-ink-raised border border-copper-deep flex flex-col"
      >
        <NodePicker
          autoFocus
          onDismiss={onClose}
          onPick={(k) => {
            onPick(k)
            onClose()
          }}
        />
      </div>
    </div>
  )
}
