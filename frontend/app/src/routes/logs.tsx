import { useMemo, useRef, useState } from 'react'
import { Link, createFileRoute } from '@tanstack/react-router'
import { useVirtualizer } from '@tanstack/react-virtual'
import { useDebouncedValue } from '@tanstack/react-pacer'
import { AlertTriangle, Download, Search } from 'lucide-react'
import { listLogs, listEnvironments, listWorkflows } from '#/lib/api/client'
import { Btn, Empty, Hash, PageHeader, Select } from '#/components/ui'
import { absolute, bytes } from '#/lib/format'
import { downloadCsv, downloadJson, exportName } from '#/lib/export'
import { m } from '#/paraglide/messages'
import { getLocale } from '#/paraglide/runtime'
import type { EventType, LogLine } from '#/lib/api/types'
import { cn } from '#/lib/utils'
import { useNarrow } from '#/lib/use-narrow'

export const Route = createFileRoute('/logs')({
  loader: async () => ({
    lines: await listLogs({ limit: 4000 }),
    workflows: await listWorkflows(),
    environments: await listEnvironments(),
  }),
  component: Logs,
})

/* The log as a ledger, not a console.

   Every line is one event from one chain, so the columns are the ones that let
   you tie a line back to a record: sequence, chain hash, which run, which
   node. Nothing is colour-coded by severity — an event log has no severities,
   it has types, and the only thing that earns vermillion is a row whose stored
   hash and recomputed hash disagree.

   The list is virtualised because a retention window is tens of thousands of
   lines and the browser should render the forty that are on screen. */
function Logs() {
  const { lines, workflows, environments } = Route.useLoaderData()
  const locale = getLocale()

  const [rawQuery, setRawQuery] = useState('')
  /* Typing filters thousands of rows, so the input stays responsive and the
     filter runs once the typing settles. */
  const [query] = useDebouncedValue(rawQuery, { wait: 120 })
  const [workflow, setWorkflow] = useState('')
  const [env, setEnv] = useState('')
  const [type, setType] = useState<EventType | ''>('')
  const [divergedOnly, setDivergedOnly] = useState(false)

  const types = useMemo(
    () => [...new Set(lines.map((l) => l.type))].sort(),
    [lines],
  )

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase()
    return lines.filter((l) => {
      if (workflow && l.workflow !== workflow) return false
      if (env && l.env !== env) return false
      if (type && l.type !== type) return false
      if (divergedOnly && !l.recomputedHash) return false
      if (
        q &&
        !`${l.type} ${l.node ?? ''} ${l.actor} ${l.runId} ${l.workflowName} ${l.eventHash}`
          .toLowerCase()
          .includes(q)
      )
        return false
      return true
    })
  }, [lines, query, workflow, env, type, divergedOnly])

  const narrow = useNarrow()
  const scroller = useRef<HTMLDivElement>(null)
  const rows = useVirtualizer({
    count: filtered.length,
    getScrollElement: () => scroller.current,
    estimateSize: () => (narrow ? 62 : 38),
    overscan: 12,
  })

  const exportRows = () =>
    downloadCsv(
      exportName('logs', 'filtered', new Date().toISOString(), 'csv'),
      [
        { key: 'seq', get: (l: LogLine) => l.seq },
        { key: 'created_at', get: (l) => l.createdAt },
        { key: 'run_id', get: (l) => l.runId },
        { key: 'workflow', get: (l) => l.workflow },
        { key: 'environment', get: (l) => l.env },
        { key: 'type', get: (l) => l.type },
        { key: 'node', get: (l) => l.node ?? '' },
        { key: 'actor', get: (l) => l.actor },
        { key: 'payload_hash', get: (l) => l.payloadHash },
        { key: 'prev_hash', get: (l) => l.prevHash },
        { key: 'event_hash', get: (l) => l.eventHash },
        { key: 'recomputed_hash', get: (l) => l.recomputedHash ?? '' },
        { key: 'payload_bytes', get: (l) => l.payloadBytes },
      ],
      filtered,
    )

  return (
    <>
      <PageHeader
        title={m.logs_title()}
        subtitle={m.logs_subtitle()}
        actions={
          <>
            <Btn size="sm" variant="ghost" onClick={exportRows}>
              <Download className="size-3.5" />
              {m.usage_export_csv()}
            </Btn>
            <Btn
              size="sm"
              variant="ghost"
              onClick={() =>
                downloadJson(
                  exportName('logs', 'filtered', new Date().toISOString(), 'json'),
                  filtered,
                )
              }
            >
              {m.usage_export_json()}
            </Btn>
          </>
        }
      />

      {/* ------------------------------------------------------- filters */}
      <div className="flex flex-wrap items-end gap-3 border-y border-rule py-4 mb-5">
        <label className="flex items-center gap-2 border-b border-rule focus-within:border-copper transition-colors flex-1 min-w-[14rem]">
          <Search className="size-3.5 text-bone-faint shrink-0" />
          <span className="sr-only">{m.logs_search()}</span>
          <input
            value={rawQuery}
            onChange={(e) => setRawQuery(e.target.value)}
            placeholder={m.logs_search_ph()}
            className="w-full bg-transparent text-bone py-2 placeholder:text-bone-faint focus:outline-none"
          />
        </label>

        <Select value={workflow} onChange={(e) => setWorkflow(e.target.value)} aria-label={m.common_workflow()}>
          <option value="">{m.logs_all_workflows()}</option>
          {workflows.map((w) => (
            <option key={w.slug} value={w.slug}>
              {w.name}
            </option>
          ))}
        </Select>

        <Select value={env} onChange={(e) => setEnv(e.target.value)} aria-label={m.common_environment()}>
          <option value="">{m.logs_all_envs()}</option>
          {environments
            .filter((e) => e.kind !== 'draft')
            .map((e) => (
              <option key={e.slug} value={e.slug}>
                {e.name}
              </option>
            ))}
        </Select>

        <Select
          value={type}
          onChange={(e) => setType(e.target.value as EventType | '')}
          aria-label={m.logs_type()}
        >
          <option value="">{m.logs_all_types()}</option>
          {types.map((t) => (
            <option key={t} value={t}>
              {t}
            </option>
          ))}
        </Select>

        <Btn
          size="sm"
          variant={divergedOnly ? 'danger' : 'quiet'}
          aria-pressed={divergedOnly}
          onClick={() => setDivergedOnly((v) => !v)}
        >
          <AlertTriangle className="size-3.5" />
          {m.logs_diverged_only()}
        </Btn>

        <span className="app-micro text-bone-faint ml-auto">
          {m.logs_count({ shown: String(filtered.length), total: String(lines.length) })}
        </span>
      </div>

      {/* ---------------------------------------------------------- rows */}
      {filtered.length === 0 ? (
        <Empty title={m.logs_empty()} hint={m.logs_empty_hint()} />
      ) : (
        <div className="border border-rule">
          {/* The column head is outside the scroller so it stays put. */}
          <div className="hidden lg:grid grid-cols-[5rem_9rem_1fr_9rem_9rem_6rem] gap-4 border-b border-rule px-4 py-2 bg-ink-raised">
            {[m.logs_col_seq(), m.logs_col_time(), m.logs_col_event(), m.logs_col_run(), m.logs_col_hash(), m.logs_col_size()].map(
              (h, i) => (
                <span key={i} className={cn('app-label text-bone-faint', i >= 4 && 'text-right')}>
                  {h}
                </span>
              ),
            )}
          </div>

          <div ref={scroller} className="h-[62vh] overflow-auto">
            <div style={{ height: rows.getTotalSize(), position: 'relative' }}>
              {rows.getVirtualItems().map((v) => {
                const line = filtered[v.index]
                return (
                  <div
                    key={`${line.runId}-${line.seq}`}
                    data-index={v.index}
                    ref={rows.measureElement}
                    style={{
                      position: 'absolute',
                      top: 0,
                      left: 0,
                      width: '100%',
                      transform: `translateY(${v.start}px)`,
                    }}
                    className={cn(
                      'border-b border-rule',
                      line.recomputedHash && 'bg-vermillion/6',
                    )}
                  >
                    <Row line={line} locale={locale} />
                  </div>
                )
              })}
            </div>
          </div>
        </div>
      )}
    </>
  )
}

function Row({ line, locale }: { line: LogLine; locale: string }) {
  return (
    <div className="lg:grid lg:grid-cols-[5rem_9rem_1fr_9rem_9rem_6rem] gap-4 px-4 py-2 items-baseline flex flex-wrap">
      <span className="app-data text-bone-faint">{line.seq}</span>
      <span className="app-data text-bone-faint truncate">{absolute(line.createdAt, locale)}</span>

      <span className="min-w-0 flex items-baseline gap-2 basis-full lg:basis-auto">
        <span className={cn('app-data', line.recomputedHash ? 'text-vermillion' : 'text-bone')}>
          {line.type}
        </span>
        {line.node && <span className="text-bone-dim truncate">{line.node}</span>}
        <span className="app-micro text-bone-faint truncate">{line.actor}</span>
      </span>

      <Link
        to="/runs/$runId"
        params={{ runId: line.runId }}
        className="app-data text-copper hover:text-copper-bright transition-colors truncate"
      >
        {line.runId.slice(0, 8)}
      </Link>

      <span className="lg:text-right">
        <Hash value={line.eventHash} tone={line.recomputedHash ? 'bad' : 'default'} />
      </span>

      <span className="app-data text-bone-faint lg:text-right">{bytes(line.payloadBytes, locale)}</span>
    </div>
  )
}
