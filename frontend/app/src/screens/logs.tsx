import { useDebouncedValue } from '@tanstack/react-pacer'
import { Link } from '@tanstack/react-router'
import { useVirtualizer } from '@tanstack/react-virtual'
import { AlertTriangle, ChevronRight, Download, Search } from 'lucide-react'
import { useEffect, useMemo, useRef, useState } from 'react'
import { Code } from '#/components/code'
import { ConfigList } from '#/components/flow/config-list'
import { SPEC } from '#/components/flow/node-kinds'
import { Btn, Empty, Hash, PageHeader, Select, Stamp } from '#/components/ui'
import {
  getDefinition,
  getRun,
  getStepDetail,
  listEnvironments,
  listLogs,
  listWorkflows,
  type Scope,
} from '#/lib/api/client'
import type { DefNode, EventType, LogLine, StepDetail } from '#/lib/api/types'
import { downloadCsv, downloadJson, exportName } from '#/lib/export'
import { absolute, bytes, duration } from '#/lib/format'
import { useSpace } from '#/lib/space'
import { useNarrow } from '#/lib/use-narrow'
import { cn } from '#/lib/utils'
import { m } from '#/paraglide/messages'
import { getLocale } from '#/paraglide/runtime'

export async function loadLogs(scope: Scope) {
  return {
    /* A window of the log, filtered and virtualised in the browser. The API
       pages it; this asks for the window whole because typing into the filter
       has to be instant, and a round trip per keystroke is not. */
    lines: await listLogs({ limit: 4000 }, scope),
    workflows: await listWorkflows(scope),
    environments: await listEnvironments(),
  }
}

/* The log as a ledger, not a console.

   Every line is one event from one chain, so the columns are the ones that let
   you tie a line back to a record: sequence, chain hash, which run, which
   node. Nothing is colour-coded by severity — an event log has no severities,
   it has types, and the only thing that earns vermillion is a row whose stored
   hash and recomputed hash disagree.

   The list is virtualised because a retention window is tens of thousands of
   lines and the browser should render the forty that are on screen. */
export function LogsScreen({
  lines,
  workflows,
  environments,
}: Awaited<ReturnType<typeof loadLogs>>) {
  const locale = getLocale()

  const [rawQuery, setRawQuery] = useState('')
  /* Typing filters thousands of rows, so the input stays responsive and the
     filter runs once the typing settles. */
  const [query] = useDebouncedValue(rawQuery, { wait: 120 })
  const [workflow, setWorkflow] = useState('')
  const [env, setEnv] = useState('')
  const [type, setType] = useState<EventType | ''>('')
  const [divergedOnly, setDivergedOnly] = useState(false)

  const types = useMemo(() => [...new Set(lines.map((l) => l.type))].sort(), [lines])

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

  /* One row open at a time. Two open rows in a virtualised list means two
     detail fetches and a scroll position nobody asked for. */
  const [openKey, setOpenKey] = useState<string | null>(null)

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

        <Select
          value={workflow}
          onChange={(e) => setWorkflow(e.target.value)}
          aria-label={m.common_workflow()}
        >
          <option value="">{m.logs_all_workflows()}</option>
          {workflows.map((w) => (
            <option key={w.slug} value={w.slug}>
              {w.name}
            </option>
          ))}
        </Select>

        <Select
          value={env}
          onChange={(e) => setEnv(e.target.value)}
          aria-label={m.common_environment()}
        >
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
          {m.logs_count({
            shown: String(filtered.length),
            total: String(lines.length),
          })}
        </span>
      </div>

      {/* ---------------------------------------------------------- rows */}
      {filtered.length === 0 ? (
        <Empty title={m.logs_empty()} hint={m.logs_empty_hint()} />
      ) : (
        <div className="border border-rule">
          {/* The column head is outside the scroller so it stays put. */}
          <div className="hidden lg:grid grid-cols-[5rem_9rem_1fr_9rem_9rem_6rem] gap-4 border-b border-rule px-4 py-2 bg-ink-raised">
            {[
              m.logs_col_seq(),
              m.logs_col_time(),
              m.logs_col_event(),
              m.logs_col_run(),
              m.logs_col_hash(),
              m.logs_col_size(),
            ].map((h, i) => (
              // biome-ignore lint/suspicious/noArrayIndexKey: a fixed header row; the index is the column
              <span key={i} className={cn('app-label text-bone-faint', i >= 4 && 'text-right')}>
                {h}
              </span>
            ))}
          </div>

          <div ref={scroller} className="h-[62vh] overflow-auto">
            <div style={{ height: rows.getTotalSize(), position: 'relative' }}>
              {rows.getVirtualItems().map((v) => {
                const line = filtered[v.index]
                const key = `${line.runId}-${line.seq}`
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
                    className={cn('border-b border-rule', line.recomputedHash && 'bg-vermillion/6')}
                  >
                    <Row
                      line={line}
                      locale={locale}
                      open={openKey === key}
                      onToggle={() => setOpenKey((prev) => (prev === key ? null : key))}
                    />
                    {openKey === key && <LineDetail line={line} lines={filtered} locale={locale} />}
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

function Row({
  line,
  locale,
  open,
  onToggle,
}: {
  line: LogLine
  locale: string
  open: boolean
  onToggle: () => void
}) {
  const space = useSpace()
  return (
    <div className="lg:grid lg:grid-cols-[5rem_9rem_1fr_9rem_9rem_6rem] gap-4 px-4 py-2 items-baseline flex flex-wrap">
      <button
        type="button"
        onClick={onToggle}
        aria-expanded={open}
        aria-label={open ? m.logs_collapse() : m.logs_expand()}
        className="app-data text-bone-faint inline-flex items-center gap-1.5 hover:text-copper transition-colors inline-target"
      >
        <ChevronRight className={cn('size-3 transition-transform', open && 'rotate-90')} />
        {line.seq}
      </button>
      <span className="app-data text-bone-faint truncate">{absolute(line.createdAt, locale)}</span>

      <span className="min-w-0 flex items-baseline gap-2 basis-full lg:basis-auto">
        {/* The type is the row's own link: the chevron opens it in place, this
            opens the page you can send to somebody. */}
        <Link
          to={space.logDetail(line.runId, line.seq).to}
          params={space.logDetail(line.runId, line.seq).params as never}
          className={cn(
            'app-data hover:text-copper transition-colors inline-target',
            line.recomputedHash ? 'text-vermillion' : 'text-bone',
          )}
        >
          {line.type}
        </Link>
        {line.node && <span className="text-bone-dim truncate">{line.node}</span>}
        <span className="app-micro text-bone-faint truncate">{line.actor}</span>
      </span>

      <Link
        to={space.runDetail(line.runId).to}
        params={space.runDetail(line.runId).params as never}
        className="app-data text-copper hover:text-copper-bright transition-colors truncate"
      >
        {line.runId.slice(0, 8)}
      </Link>

      <span className="lg:text-right">
        <Hash value={line.eventHash} tone={line.recomputedHash ? 'bad' : 'default'} />
      </span>

      <span className="app-data text-bone-faint lg:text-right">
        {bytes(line.payloadBytes, locale)}
      </span>
    </div>
  )
}

/* The row, opened.

   A log line on its own answers "what happened"; the questions that follow are
   always the same — what was this node configured to do, what went in, what
   came out, how long it took, and what sat either side of it. All of that is
   fetched here rather than loaded for four thousand rows nobody expands. */
function LineDetail({ line, lines, locale }: { line: LogLine; lines: LogLine[]; locale: string }) {
  const space = useSpace()
  const [detail, setDetail] = useState<StepDetail | null>(null)
  const [node, setNode] = useState<DefNode | null>(null)
  const [elapsedMs, setElapsedMs] = useState<number | null>(null)
  const [loading, setLoading] = useState(true)

  useEffect(() => {
    let live = true
    setLoading(true)
    setDetail(null)
    setNode(null)
    ;(async () => {
      const run = await getRun(line.runId)
      const definition = await getDefinition(run.defHash)
      if (!live) return
      setNode(definition.nodes.find((n) => n.id === line.node) ?? null)
      if (line.node) {
        const step = await getStepDetail(line.runId, line.node)
        if (!live) return
        setDetail(step)
        /* Elapsed is folded from the step's own events rather than stored, so
           it can never disagree with the rows above it. */
        const times = step.events.map((e) => Date.parse(e.createdAt))
        setElapsedMs(times.length > 1 ? Math.max(...times) - Math.min(...times) : null)
      }
    })().finally(() => {
      if (live) setLoading(false)
    })
    return () => {
      live = false
    }
  }, [line.runId, line.node])

  /* Neighbours within the same run, in chain order — not the rows that happen
     to sit next to this one after filtering. */
  const sameRun = lines.filter((l) => l.runId === line.runId).sort((a, b) => a.seq - b.seq)
  const at = sameRun.findIndex((l) => l.seq === line.seq)
  const previous = at > 0 ? sameRun[at - 1] : null
  const next = at >= 0 && at < sameRun.length - 1 ? sameRun[at + 1] : null

  const spec = node ? SPEC.get(node.kind) : undefined

  return (
    <div className="border-t border-rule bg-ink-deep px-4 py-5 grid gap-5 lg:grid-cols-2">
      <dl className="grid grid-cols-2 gap-x-4 gap-y-4 lg:col-span-2">
        <Fact label={m.logs_node_type()}>
          {/* The readable name first; the dotted key underneath for anyone who
              needs to grep the definition for it. */}
          {spec ? (
            <>
              <span className="text-bone font-sans">{spec.label()}</span>
              <span className="block app-micro text-bone-faint mt-0.5">{node?.kind}</span>
            </>
          ) : (
            <span className="text-bone-faint">{line.node ?? '—'}</span>
          )}
        </Fact>
        <Fact label={m.logs_result()}>
          <Stamp
            tone={
              line.recomputedHash
                ? 'bad'
                : line.runState === 'failed'
                  ? 'bad'
                  : line.runState === 'completed'
                    ? 'ok'
                    : 'wait'
            }
          >
            {line.runState}
          </Stamp>
        </Fact>
        <Fact label={m.logs_processing()}>
          {elapsedMs === null ? '—' : duration(elapsedMs, locale)}
        </Fact>
        <Fact label={m.common_actor()}>{line.actor}</Fact>
      </dl>

      {loading && <p className="app-micro text-bone-faint lg:col-span-2">{m.trace_loading()}</p>}

      {node && Object.keys(node.config).length > 0 && (
        <section className="min-w-0">
          <p className="app-label text-bone-faint mb-3">{m.logs_config()}</p>
          <ConfigList node={node} />
        </section>
      )}
      {detail?.input && <Block title={m.logs_input()} value={detail.input} />}
      {detail?.output && <Block title={m.logs_output()} value={detail.output} />}
      {line.payload && !detail?.output && <Block title={m.logs_output()} value={line.payload} />}

      <div className="lg:col-span-2 grid sm:grid-cols-2 gap-4 border-t border-rule pt-4">
        <Neighbour
          label={m.logs_prev_step()}
          line={previous}
          empty={m.logs_no_prev()}
          locale={locale}
        />
        <Neighbour
          label={m.logs_next_step()}
          line={next}
          empty={m.logs_no_next()}
          locale={locale}
        />
      </div>

      <p className="lg:col-span-2 flex flex-wrap gap-x-6 gap-y-2">
        <Link
          to={space.logDetail(line.runId, line.seq).to}
          params={space.logDetail(line.runId, line.seq).params as never}
          className="app-label text-copper hover:text-copper-bright transition-colors"
        >
          {m.logs_open_event()}
        </Link>
        <Link
          to={space.runDetail(line.runId).to}
          params={space.runDetail(line.runId).params as never}
          className="app-label text-bone-dim hover:text-copper transition-colors"
        >
          {m.logs_open_run()}
        </Link>
      </p>
    </div>
  )
}

function Fact({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <div className="min-w-0">
      <dt className="app-label text-bone-faint">{label}</dt>
      <dd className="app-data text-bone mt-1.5">{children}</dd>
    </div>
  )
}

function Block({ title, value }: { title: string; value: Record<string, unknown> }) {
  return (
    <section className="min-w-0">
      <p className="app-label text-bone-faint mb-2">{title}</p>
      <Code code={JSON.stringify(value, null, 2)} lang="json" className="app-data" />
    </section>
  )
}

function Neighbour({
  label,
  line,
  empty,
  locale,
}: {
  label: string
  line: LogLine | null
  empty: string
  locale: string
}) {
  return (
    <div className="min-w-0">
      <p className="app-label text-bone-faint mb-2">{label}</p>
      {line ? (
        <p className="flex flex-wrap items-baseline gap-x-3 gap-y-1">
          <span className="app-data text-bone-faint">{line.seq}</span>
          <span className="app-data text-bone truncate">{line.type}</span>
          {line.node && <span className="text-bone-dim truncate">{line.node}</span>}
          <span className="app-micro text-bone-faint">{absolute(line.createdAt, locale)}</span>
        </p>
      ) : (
        <p className="app-micro text-bone-faint">{empty}</p>
      )}
    </div>
  )
}
