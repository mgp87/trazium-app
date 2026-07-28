import { useMemo, useState } from 'react'
import { Link } from '@tanstack/react-router'
import {
  createColumnHelper,
  flexRender,
  getCoreRowModel,
  getSortedRowModel,
  useReactTable,
  type SortingState,
} from '@tanstack/react-table'
import { AlertTriangle, ArrowDown, ArrowUp, ChevronsUpDown } from 'lucide-react'
import type { Run } from '#/lib/api/types'
import { StateStamp, Table, Td, Th } from './ui'
import { duration, money, relative } from '#/lib/format'
import { getLocale } from '#/paraglide/runtime'
import { m } from '#/paraglide/messages'
import { cn } from '#/lib/utils'

/** Column metadata the ledger layout needs, beyond what Table Core models. */
interface ColMeta {
  align?: string
  width?: string
  /** Dropped in the dashboard's condensed view, and on narrow screens. */
  secondary?: boolean
  /** The cell owns its own padding, because it contains a full-bleed link. */
  flush?: boolean
}

const column = createColumnHelper<Run>()

export function RunsTable({ runs, compact = false }: { runs: Run[]; compact?: boolean }) {
  const locale = getLocale()
  const [sorting, setSorting] = useState<SortingState>([{ id: 'startedAt', desc: true }])

  const columns = useMemo(
    () => [
      column.accessor('id', {
        header: () => m.common_run(),
        cell: (c) => (
          <Link
            to="/runs/$runId"
            params={{ runId: c.getValue() }}
            className="block px-4 py-3 text-copper hover:text-copper-bright transition-colors"
          >
            {c.getValue().slice(0, 8)}
          </Link>
        ),
        meta: { flush: true, width: 'w-px' } satisfies ColMeta,
      }),
      column.accessor('workflowName', {
        header: () => m.common_workflow(),
        cell: (c) => <span className="text-bone">{c.getValue()}</span>,
      }),
      column.accessor('env', {
        header: () => m.common_environment(),
        cell: (c) => <span className="text-bone-faint">{c.getValue()}</span>,
        meta: { secondary: true } satisfies ColMeta,
      }),
      column.accessor('state', {
        header: () => m.common_state(),
        cell: (c) => <StateStamp state={c.getValue()} />,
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
    [locale],
  )

  const table = useReactTable({
    data: runs,
    columns,
    state: { sorting },
    onSortingChange: setSorting,
    getCoreRowModel: getCoreRowModel(),
    getSortedRowModel: getSortedRowModel(),
  })

  const metaOf = (def: { meta?: unknown }) => (def.meta ?? {}) as ColMeta

  return (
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
                  className={cn(meta.align, meta.width, meta.secondary && 'hidden lg:table-cell')}
                  aria-sort={
                    sorted === 'asc'
                      ? 'ascending'
                      : sorted === 'desc'
                        ? 'descending'
                        : 'none'
                  }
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
                      <ChevronsUpDown className="size-3 opacity-30" aria-hidden="true" />
                    )}
                  </button>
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
  )
}
