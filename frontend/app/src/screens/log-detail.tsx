import { Link } from '@tanstack/react-router'
import { AlertTriangle, ArrowLeft, ArrowRight } from 'lucide-react'
import { Code } from '#/components/code'
import { ConfigList } from '#/components/flow/config-list'
import { SPEC } from '#/components/flow/node-kinds'
import { Hash, PageHeader, Panel, StateStamp } from '#/components/ui'
import { getDefinition, getRun, getStepDetail, listEvents, NotFoundError } from '#/lib/api/client'
import type { LogLine } from '#/lib/api/types'
import { absolute, bytes, duration } from '#/lib/format'
import { useSpace } from '#/lib/space'
import { cn } from '#/lib/utils'
import { m } from '#/paraglide/messages'
import { getLocale } from '#/paraglide/runtime'

/* One event, in full.

   The expandable row in the log is for scanning; this is the page you land on
   from an alert, a link in a ticket, or a colleague's message. Everything about
   the event is here — the definition's configuration for the node, the payloads
   either side of it, the chain hashes, and the events before and after it in
   the same run — so nobody has to reconstruct the context by hand. */

export async function loadLogDetail(runId: string, seqParam: string) {
  const seq = Number(seqParam)
  const run = await getRun(runId)
  /* This run's own chain, not a window of the whole log filtered down to it.
     The neighbours have to be the chain's — the row above in a filtered log is
     rarely the previous event — and reading one run's events is one request
     rather than twenty thousand lines to throw most of away. */
  const events = await listEvents(runId)
  const lines: LogLine[] = events.map((event) => ({
    ...event,
    workflow: run.workflow,
    workflowName: run.workflowName,
    env: run.env,
    runState: run.state,
  }))
  const line = lines.find((l) => l.seq === seq)
  if (!line) throw new NotFoundError(`event ${runId}#${seqParam}`)

  const definition = await getDefinition(run.defHash)
  return {
    run,
    line,
    definition,
    node: definition.nodes.find((n) => n.id === line.node) ?? null,
    detail: line.node ? await getStepDetail(runId, line.node) : null,
    neighbours: neighboursOf(lines, seq),
  }
}

function neighboursOf(lines: LogLine[], seq: number) {
  const ordered = [...lines].sort((a, b) => a.seq - b.seq)
  const at = ordered.findIndex((l) => l.seq === seq)
  return {
    previous: at > 0 ? ordered[at - 1] : null,
    next: at >= 0 && at < ordered.length - 1 ? ordered[at + 1] : null,
  }
}

export function LogDetailScreen({
  run,
  line,
  node,
  detail,
  neighbours,
}: Awaited<ReturnType<typeof loadLogDetail>>) {
  const space = useSpace()
  const locale = getLocale()
  const spec = node ? SPEC.get(node.kind) : undefined
  const diverged = Boolean(line.recomputedHash)

  /* Folded from this step's own events rather than stored, so it can never
     disagree with the rows it is folded from. */
  const times = (detail?.events ?? []).map((e) => Date.parse(e.createdAt))
  const elapsedMs = times.length > 1 ? Math.max(...times) - Math.min(...times) : null

  return (
    <>
      <PageHeader
        title={m.logline_title({ seq: String(line.seq) })}
        subtitle={line.type}
        actions={
          <>
            <Link
              to={space.runDetail(run.id).to}
              params={space.runDetail(run.id).params as never}
              className="app-label text-copper hover:text-copper-bright transition-colors"
            >
              {m.logs_open_run()}
            </Link>
            <Link
              to={space.logs.to}
              params={space.logs.params as never}
              className="app-label text-bone-dim hover:text-copper transition-colors"
            >
              {m.logs_title()}
            </Link>
          </>
        }
      />

      {diverged && (
        <p className="flex items-start gap-3 border border-vermillion bg-vermillion/8 text-vermillion px-4 py-3 mb-8 max-w-[76ch]">
          <AlertTriangle className="size-4 shrink-0 mt-0.5" />
          {m.logline_diverged()}
        </p>
      )}

      {/* ------------------------------------------------------- the facts */}
      <dl className="grid grid-cols-2 md:grid-cols-3 xl:grid-cols-6 gap-x-6 gap-y-8 border-y border-rule py-6 mb-10">
        <Fact label={m.common_workflow()}>
          <Link
            to={space.workflow(line.workflow).to}
            params={space.workflow(line.workflow).params as never}
            className="text-copper hover:text-copper-bright transition-colors"
          >
            {line.workflowName}
          </Link>
        </Fact>
        <Fact label={m.common_environment()}>{line.env}</Fact>
        <Fact label={m.common_run()}>
          <Link
            to={space.runDetail(run.id).to}
            params={space.runDetail(run.id).params as never}
            className="text-copper hover:text-copper-bright transition-colors"
          >
            {run.id.slice(0, 8)}
          </Link>
        </Fact>
        <Fact label={m.logs_result()}>
          <StateStamp state={line.runState} />
        </Fact>
        <Fact label={m.logs_processing()}>
          {elapsedMs === null ? '—' : duration(elapsedMs, locale)}
        </Fact>
        <Fact label={m.common_actor()}>{line.actor}</Fact>
      </dl>

      <div className="grid gap-6 lg:grid-cols-2 mb-10">
        {/* ---------------------------------------------------- the node */}
        <Panel label={m.logs_node_type()}>
          {node ? (
            <>
              <p className="text-bone text-[1.0625rem]">{spec?.label() ?? node.kind}</p>
              <p className="app-data text-bone-faint mt-1">{node.kind}</p>
              {spec && <p className="text-bone-dim mt-3 max-w-[52ch]">{spec.blurb()}</p>}
              <p className="app-label text-bone-faint mt-5">{m.editor_node_id()}</p>
              <p className="app-data text-bone mt-1.5">{node.id}</p>
            </>
          ) : (
            <p className="text-bone-faint">{m.logline_no_node()}</p>
          )}
        </Panel>

        {/* -------------------------------------------------- the chain */}
        <Panel label={m.logline_chain()}>
          <dl className="grid gap-4">
            <Fact label={m.common_time()}>{absolute(line.createdAt, locale)}</Fact>
            <Fact label={m.logline_prev_hash()}>
              <Hash value={line.prevHash} />
            </Fact>
            <Fact label={m.logline_payload_hash()}>
              <Hash value={line.payloadHash} />
            </Fact>
            <Fact label={m.common_chain_hash()}>
              <Hash value={line.eventHash} tone={diverged ? 'bad' : 'default'} />
            </Fact>
            {line.recomputedHash && (
              <Fact label={m.logline_recomputed()}>
                <Hash value={line.recomputedHash} tone="bad" />
              </Fact>
            )}
            <Fact label={m.logs_col_size()}>{bytes(line.payloadBytes, locale)}</Fact>
          </dl>
        </Panel>
      </div>

      {/* ------------------------------------------------------- payloads */}
      {node && Object.keys(node.config).length > 0 && (
        <section className="mb-8">
          <h2 className="app-label text-bone-faint pb-3 border-b border-copper-deep mb-4">
            {m.logs_config()}
          </h2>
          <ConfigList node={node} className="max-w-[76ch]" />
          <details className="mt-4">
            <summary className="app-micro text-bone-faint hover:text-copper transition-colors">
              {m.config_raw()}
            </summary>
            <div className="border border-rule bg-ink-raised mt-2">
              <Code code={JSON.stringify(node.config, null, 2)} lang="json" className="app-data" />
            </div>
          </details>
        </section>
      )}
      {detail?.input && <Block title={m.logs_input()} value={detail.input} />}
      {detail?.output && <Block title={m.logs_output()} value={detail.output} />}
      {line.payload && !detail?.output && <Block title={m.logs_output()} value={line.payload} />}

      {/* ------------------------------------------------------ the step */}
      {detail && detail.events.length > 0 && (
        <section className="mb-10">
          <h2 className="app-label text-bone-faint pb-3 border-b border-copper-deep mb-1">
            {m.trace_events()}
          </h2>
          <ol>
            {detail.events.map((event) => (
              <li key={event.seq} className="border-b border-rule">
                <Link
                  to={space.logDetail(run.id, event.seq).to}
                  params={space.logDetail(run.id, event.seq).params as never}
                  className={cn(
                    'flex flex-wrap items-baseline gap-x-4 gap-y-1 px-1 py-3 transition-colors hover:bg-copper/5',
                    event.seq === line.seq && 'bg-copper/8',
                  )}
                >
                  <span className="app-data text-bone-faint w-10">{event.seq}</span>
                  <span
                    className={cn(
                      'app-data truncate min-w-0 flex-1',
                      event.recomputedHash ? 'text-vermillion' : 'text-bone',
                    )}
                  >
                    {event.type}
                  </span>
                  <span className="app-micro text-bone-faint">
                    {absolute(event.createdAt, locale)}
                  </span>
                </Link>
              </li>
            ))}
          </ol>
        </section>
      )}

      {/* ----------------------------------------------------- neighbours */}
      <nav className="grid sm:grid-cols-2 gap-4 border-t border-rule pt-6">
        <Neighbour
          line={neighbours.previous}
          runId={run.id}
          label={m.logs_prev_step()}
          empty={m.logs_no_prev()}
          side="previous"
          locale={locale}
        />
        <Neighbour
          line={neighbours.next}
          runId={run.id}
          label={m.logs_next_step()}
          empty={m.logs_no_next()}
          side="next"
          locale={locale}
        />
      </nav>
    </>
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

function Block({ title, value }: { title: string; value: Record<string, unknown> }) {
  return (
    <section className="mb-8">
      <h2 className="app-label text-bone-faint pb-3 border-b border-copper-deep mb-3">{title}</h2>
      <div className="border border-rule bg-ink-raised">
        <Code code={JSON.stringify(value, null, 2)} lang="json" className="app-data" />
      </div>
    </section>
  )
}

function Neighbour({
  line,
  runId,
  label,
  empty,
  side,
  locale,
}: {
  line: LogLine | null
  runId: string
  label: string
  empty: string
  side: 'previous' | 'next'
  locale: string
}) {
  const space = useSpace()
  if (!line) {
    return (
      <div className={cn('min-w-0', side === 'next' && 'sm:text-right')}>
        <p className="app-label text-bone-faint">{label}</p>
        <p className="app-micro text-bone-faint mt-2">{empty}</p>
      </div>
    )
  }

  return (
    <Link
      to={space.logDetail(runId, line.seq).to}
      params={space.logDetail(runId, line.seq).params as never}
      className={cn(
        'min-w-0 block border border-rule px-4 py-3 transition-colors hover:border-copper hover:bg-copper/5',
        side === 'next' && 'sm:text-right',
      )}
    >
      <p className="app-label text-bone-faint flex items-center gap-2 sm:justify-start">
        {side === 'previous' && <ArrowLeft className="size-3" />}
        {label}
        {side === 'next' && <ArrowRight className="size-3" />}
      </p>
      <p className="app-data text-bone mt-2 truncate">
        {line.seq} · {line.type}
      </p>
      <p className="app-micro text-bone-faint mt-1 truncate">
        {line.node ?? '—'} · {absolute(line.createdAt, locale)}
      </p>
    </Link>
  )
}
