import { Link } from '@tanstack/react-router'
import {
  type ColumnSizingState,
  createColumnHelper,
  flexRender,
  getCoreRowModel,
  getSortedRowModel,
  type SortingState,
  useReactTable,
  type VisibilityState,
} from '@tanstack/react-table'
import { AlertTriangle, ArrowDown, ArrowUp, ChevronsUpDown, Columns3 } from 'lucide-react'
import { useEffect, useMemo, useState } from 'react'
import type { Run } from '#/lib/api/types'
import { duration, money, relative } from '#/lib/format'
import { useSpace } from '#/lib/space'
import { cn } from '#/lib/utils'
import { m } from '#/paraglide/messages'
import { getLocale } from '#/paraglide/runtime'
import { Btn, StateStamp, Table, Td, Th } from './ui'

/** Column metadata the ledger layout needs, beyond what Table Core models. */
interface ColMeta {
  align?: string
  width?: string
  /** Dropped in the dashboard's condensed view, and on narrow screens. */
  secondary?: boolean
  /** Allowed onto a second line below `sm`, so the row fits without scrolling. */
  wrap?: boolean
  /** The cell owns its own padding, because it contains a full-bleed link. */
  flush?: boolean
}

const column = createColumnHelper<Run>()

/* Column choices are the reader's, not the page's, so they persist per table
   and survive a reload. localStorage rather than the URL: nobody wants their
   column widths in a link they paste to a colleague. */
function useStickyState<T>(key: string, initial: T): [T, (next: T) => void] {
  const [value, setValue] = useState<T>(initial)

  // Read after mount: the server has no localStorage and would hydrate a
  // different tree.
  useEffect(() => {
    const stored = window.localStorage.getItem(key)
    if (stored) {
      try {
        setValue(JSON.parse(stored) as T)
      } catch {
        window.localStorage.removeItem(key)
      }
    }
  }, [key])

  return [
    value,
    (next: T) => {
      setValue(next)
      window.localStorage.setItem(key, JSON.stringify(next))
    },
  ]
}

export function RunsTable({
  runs,
  compact = false,
  storageKey = 'runs-table',
}: {
  runs: Run[]
  compact?: boolean
  /** Distinct per placement, so the dashboard's condensed table keeps its own. */
  storageKey?: string
}) {
  const locale = getLocale()
  /* The table renders in both URL spaces; its run links stay in whichever
     space the reader opened it from. */
  const space = useSpace()
  const [sorting, setSorting] = useState<SortingState>([{ id: 'startedAt', desc: true }])
  const [columnVisibility, setColumnVisibility] = useStickyState<VisibilityState>(
    `trazium:${storageKey}:columns`,
    {},
  )
  const [columnSizing, setColumnSizing] = useStickyState<ColumnSizingState>(
    `trazium:${storageKey}:widths`,
    {},
  )
  const [menuOpen, setMenuOpen] = useState(false)

  const columns = useMemo(
    () => [
      column.accessor('id', {
        header: () => m.common_run(),
        cell: (c) => (
          <Link
            to={space.runDetail(c.getValue()).to}
            params={space.runDetail(c.getValue()).params as never}
            className="block px-2 sm:px-4 py-3 text-copper hover:text-copper-bright transition-colors"
          >
            {c.getValue().slice(0, 8)}
          </Link>
        ),
        meta: { flush: true, width: 'w-px' } satisfies ColMeta,
      }),
      column.accessor('workflowName', {
        header: () => m.common_workflow(),
        cell: (c) => <span className="text-bone">{c.getValue()}</span>,
        meta: { wrap: true } satisfies ColMeta,
      }),
      column.accessor('env', {
        header: () => m.common_environment(),
        cell: (c) => <span className="text-bone-faint">{c.getValue()}</span>,
        meta: { secondary: true } satisfies ColMeta,
      }),
      column.accessor('state', {
        header: () => m.common_state(),
        /* `waiting_approval` sets this column's width, and at 390px its stamp
           alone was 170px of the 350px available — which is why the verdict
           was being pushed off the edge. It breaks over two lines instead. */
        cell: (c) => (
          <StateStamp state={c.getValue()} className="whitespace-normal sm:whitespace-nowrap" />
        ),
        meta: { wrap: true } satisfies ColMeta,
      }),
      column.accessor('steps', {
        header: () => m.common_steps(),
        cell: (c) => <span className="text-bone-dim">{c.getValue()}</span>,
        meta: { secondary: true, align: 'text-right' } satisfies ColMeta,
      }),
      column.accessor('durationMs', {
        header: () => m.common_duration(),
        // A running job has no duration yet; it sorts last rather than as zero.
        sortUndefined: 'last',
        cell: (c) => <span className="text-bone-dim">{duration(c.getValue(), locale)}</span>,
        meta: { secondary: true, align: 'text-right' } satisfies ColMeta,
      }),
      column.accessor('costUsd', {
        header: () => m.common_cost(),
        cell: (c) => <span className="text-bone-dim">{money(c.getValue(), locale)}</span>,
        meta: { secondary: true, align: 'text-right' } satisfies ColMeta,
      }),
      column.accessor('startedAt', {
        header: () => m.common_started(),
        cell: (c) => <span className="text-bone-faint">{relative(c.getValue(), locale)}</span>,
        meta: { secondary: true, align: 'text-right' } satisfies ColMeta,
      }),
      /* Kept out of `secondary` deliberately: with six columns at `px-4` the
         row measures ~630px in a 320px viewport, and whatever sits last is
         never seen. Verify is the reason the table exists. */
      column.accessor('chainOk', {
        header: () => m.common_verify(),
        cell: (c) => {
          const run = c.row.original
          if (run.chainOk === false) {
            return (
              <span className="inline-flex items-center gap-1.5 text-vermillion font-semibold">
                <AlertTriangle className="size-3.5" />
                {m.run_seq({ seq: String(run.divergesAt) })}
              </span>
            )
          }
          if (run.chainOk === true) return <span className="text-verdigris">✓ {m.ledger_ok()}</span>
          return <span className="text-bone-faint">—</span>
        },
        meta: { align: 'text-right' } satisfies ColMeta,
      }),
    ],
    [locale, space],
  )

  const table = useReactTable({
    data: runs,
    columns,
    state: { sorting, columnVisibility, columnSizing },
    onSortingChange: setSorting,
    onColumnVisibilityChange: (updater) =>
      setColumnVisibility(typeof updater === 'function' ? updater(columnVisibility) : updater),
    onColumnSizingChange: (updater) =>
      setColumnSizing(typeof updater === 'function' ? updater(columnSizing) : updater),
    columnResizeMode: 'onChange',
    enableColumnResizing: true,
    getCoreRowModel: getCoreRowModel(),
    getSortedRowModel: getSortedRowModel(),
  })

  const metaOf = (def: { meta?: unknown }) => (def.meta ?? {}) as ColMeta

  /* Column widths have a floor: a column dragged to nothing is a column the
     reader cannot drag back. */
  const resizeBy = (id: string, current: number, delta: number) =>
    setColumnSizing({ ...columnSizing, [id]: Math.max(60, current + delta) })

  const headerLabel = (id: string) =>
    table.getColumn(id)?.columnDef.header as (() => string) | undefined

  return (
    <>
      {/* Hidden on the dashboard's condensed placement: that table is a preview
          of the full one, and configuring a preview helps nobody. */}
      {!compact && (
        <div className="relative flex justify-end mb-2">
          <Btn
            size="sm"
            variant="quiet"
            onClick={() => setMenuOpen((v) => !v)}
            aria-expanded={menuOpen}
          >
            <Columns3 className="size-3.5" />
            {m.table_columns()}
          </Btn>

          {menuOpen && (
            <div className="absolute right-0 top-full mt-1 z-30 w-64 border border-copper-deep bg-ink-raised">
              <ul className="max-h-72 overflow-y-auto">
                {table.getAllLeafColumns().map((col) => (
                  <li key={col.id} className="border-b border-rule last:border-b-0">
                    <label className="flex items-center gap-3 px-4 py-2.5">
                      <input
                        type="checkbox"
                        checked={col.getIsVisible()}
                        onChange={col.getToggleVisibilityHandler()}
                        className="size-4 accent-copper shrink-0"
                      />
                      <span className="text-bone-dim truncate">
                        {headerLabel(col.id)?.() ?? col.id}
                      </span>
                    </label>
                  </li>
                ))}
              </ul>
              <div className="flex justify-between gap-2 px-4 py-3 border-t border-rule">
                <Btn size="sm" variant="quiet" onClick={() => setColumnSizing({})}>
                  {m.table_reset_widths()}
                </Btn>
                <Btn size="sm" variant="quiet" onClick={() => setMenuOpen(false)}>
                  {m.common_done()}
                </Btn>
              </div>
            </div>
          )}
        </div>
      )}

      {/* Below `sm` the register bleeds past the page gutter to the viewport
          edge — the widest thing on the page, as the system has it. Those 40px
          are what let the verdict column stay on screen instead of the row
          scrolling sideways with the answer off the end of it. */}
      <div className="-mx-5 sm:mx-0">
        <Table>
          <thead>
            {table.getHeaderGroups().map((group) => (
              <tr key={group.id}>
                {group.headers.map((header) => {
                  const meta = metaOf(header.column.columnDef)
                  if (compact && meta.secondary) return null
                  const sorted = header.column.getIsSorted()
                  return (
                    <Th
                      key={header.id}
                      style={
                        columnSizing[header.column.id] ? { width: header.getSize() } : undefined
                      }
                      className={cn(
                        meta.align,
                        meta.width,
                        meta.secondary && 'hidden lg:table-cell',
                      )}
                      aria-sort={
                        sorted === 'asc' ? 'ascending' : sorted === 'desc' ? 'descending' : 'none'
                      }
                    >
                      <span
                        /* The grip is absolutely placed against the cell, so the
                       header keeps its own padding and the hit area is the
                       full column height rather than a 2px line. */
                        className="relative block"
                      >
                        <button
                          type="button"
                          onClick={header.column.getToggleSortingHandler()}
                          className={cn(
                            'app-label inline-flex items-center gap-1.5 transition-colors',
                            'hover:text-copper focus-visible:text-copper',
                            sorted ? 'text-copper' : 'text-bone-faint',
                          )}
                        >
                          {flexRender(header.column.columnDef.header, header.getContext())}
                          {sorted === 'asc' ? (
                            <ArrowUp className="size-3" />
                          ) : sorted === 'desc' ? (
                            <ArrowDown className="size-3" />
                          ) : (
                            /* The resting chevron is an affordance, not information.
                         Below `sm` its width is the difference between the
                         verdict column fitting and falling off the edge. */
                            <ChevronsUpDown
                              className="size-3 opacity-30 hidden sm:block"
                              aria-hidden="true"
                            />
                          )}
                        </button>
                        {header.column.getCanResize() && (
                          /* A button rather than a bare separator: the arrow keys
                       resize it too, so a column width is not a mouse-only
                       setting. */
                          <button
                            type="button"
                            aria-label={m.table_resize()}
                            onMouseDown={header.getResizeHandler()}
                            onTouchStart={header.getResizeHandler()}
                            onKeyDown={(e) => {
                              const step = e.shiftKey ? 32 : 8
                              if (e.key === 'ArrowLeft') {
                                e.preventDefault()
                                resizeBy(header.column.id, header.getSize(), -step)
                              } else if (e.key === 'ArrowRight') {
                                e.preventDefault()
                                resizeBy(header.column.id, header.getSize(), step)
                              }
                            }}
                            className={cn(
                              'absolute -right-2 top-0 h-full w-4 cursor-col-resize select-none touch-none',
                              'after:absolute after:right-2 after:top-0 after:h-full after:w-px after:bg-transparent',
                              'hover:after:bg-copper focus-visible:after:bg-copper',
                              header.column.getIsResizing() && 'after:bg-copper',
                            )}
                          />
                        )}
                      </span>
                    </Th>
                  )
                })}
              </tr>
            ))}
          </thead>
          <tbody>
            {table.getRowModel().rows.map((row) => (
              <tr
                key={row.id}
                data-diverged={row.original.chainOk === false ? '' : undefined}
                className="group transition-colors hover:bg-copper/5 data-diverged:bg-vermillion/6"
              >
                {row.getVisibleCells().map((cell) => {
                  const meta = metaOf(cell.column.columnDef)
                  if (compact && meta.secondary) return null
                  return (
                    <Td
                      key={cell.id}
                      className={cn(
                        meta.align,
                        meta.flush && 'p-0',
                        meta.secondary && 'hidden lg:table-cell',
                        meta.wrap && 'whitespace-normal sm:whitespace-nowrap',
                      )}
                    >
                      {flexRender(cell.column.columnDef.cell, cell.getContext())}
                    </Td>
                  )
                })}
              </tr>
            ))}
          </tbody>
        </Table>
      </div>
    </>
  )
}
