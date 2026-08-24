import { Link } from '@tanstack/react-router'
import { AlertTriangle, ArrowLeft, Ban, RotateCcw, ShieldCheck } from 'lucide-react'
import { useCallback, useMemo, useState } from 'react'
import { Code } from '#/components/code'
import { RunTrace } from '#/components/run-trace'
import { Btn, Hash, PageHeader, Panel, StateStamp, Table, Td, Th } from '#/components/ui'
import { getDefinition, getRun, getStepDetail, listEvents, verifyRun } from '#/lib/api/client'
import type { RunEvent } from '#/lib/api/types'
import { absolute, bytes, duration, money, relative } from '#/lib/format'
import { edgeTrail, stepStates } from '#/lib/path'
import { useSpace } from '#/lib/space'
import { cn } from '#/lib/utils'
import { m } from '#/paraglide/messages'
import { getLocale } from '#/paraglide/runtime'

export async function loadRunDetail(runId: string) {
  const run = await getRun(runId)
  return {
    run,
    events: await listEvents(runId),
    verification: await verifyRun(runId),
    /* The graph comes from the definition this run executed, resolved by its
       hash — never from the editor's current draft. */
    definition: await getDefinition(run.defHash),
  }
}

type Tab = 'trace' | 'timeline' | 'raw' | 'verify'

export function RunDetailScreen({
  run,
  events,
  verification,
  definition,
}: Awaited<ReturnType<typeof loadRunDetail>>) {
  const space = useSpace()
  const locale = getLocale()
  const [tab, setTab] = useState<Tab>('trace')

  /* State is folded from the events and handed to the trace as a separate
     array. The component never sees a run, only a graph and a state per node. */
  const steps = useMemo(() => stepStates(run, definition, events), [run, definition, events])
  const trail = useMemo(() => edgeTrail(definition, steps), [definition, steps])
  const loadStep = useCallback((node: string) => getStepDetail(run.id, node), [run.id])
  const [selected, setSelected] = useState<RunEvent | null>(
    events.find((e) => e.recomputedHash) ?? events[events.length - 1] ?? null,
  )

  /* The `run.failed` event's own words. Only limits carry a detail today; a
     failure from a step keeps its message on the step, where the trace shows
     it. */
  const failure = useMemo(() => {
    const event = events.find((e) => e.type === 'run.failed')
    const payload = event?.payload as { error?: string; detail?: string; docs?: string } | undefined
    return payload?.error === 'limit_exceeded' && payload.detail
      ? { detail: payload.detail, docs: payload.docs }
      : null
  }, [events])

  const passed = verification.checks.filter((c) => c.verdict === 'pass').length

  return (
    <>
      <Link
        to={space.runs.to}
        params={space.runs.params as never}
        className="app-label inline-flex items-center gap-2 text-bone-faint hover:text-copper transition-colors mb-6"
      >
        <ArrowLeft className="size-3.5" />
        {m.run_back()}
      </Link>

      {/* Why a run stopped, before anything else on the page. A run that hit a
          limit is not a bug in the workflow and the difference matters: the
          event carries the number that was broken, the number allowed, and
          where to read about changing it. */}
      {failure ? (
        <p className="app-data border-l-2 border-copper-deep bg-ink-deep px-4 py-3 mb-6 text-bone">
          {failure.detail}{' '}
          {failure.docs ? (
            <a href={failure.docs} className="text-copper hover:underline">
              {m.common_learn_more()}
            </a>
          ) : null}
        </p>
      ) : null}

      <PageHeader
        title={run.id}
        subtitle={`${run.workflowName} · ${run.env}`}
        actions={
          <>
            <StateStamp state={run.state} />
            <Btn size="sm" variant="ghost">
              <RotateCcw className="size-3.5" />
              {m.run_replay()}
            </Btn>
            {(run.state === 'running' || run.state === 'waiting_approval') && (
              <Btn size="sm" variant="danger">
                <Ban className="size-3.5" />
                {m.common_cancel()}
              </Btn>
            )}
            <Btn size="sm" variant="primary">
              <ShieldCheck className="size-3.5" />
              {m.run_verify_run()}
            </Btn>
          </>
        }
      />

      {/* ------------------------------------------------------ meta strip */}
      <dl className="grid grid-cols-2 md:grid-cols-3 xl:grid-cols-6 gap-x-6 gap-y-6 border-b border-rule pb-6 mb-6">
        <Meta label={m.common_definition()}>
          <Hash value={run.defHash} tone="copper" />
        </Meta>
        <Meta label={m.run_chain_head()}>
          <Hash value={verification.chainHead} />
        </Meta>
        <Meta label={m.wf_trigger()}>
          <span className="app-data text-bone-dim">{run.trigger}</span>
        </Meta>
        <Meta label={m.common_started()}>
          <span className="app-data text-bone-dim" title={absolute(run.startedAt, locale)}>
            {relative(run.startedAt, locale)}
          </span>
        </Meta>
        <Meta label={m.common_duration()}>
          <span className="app-data text-bone-dim">{duration(run.durationMs, locale)}</span>
        </Meta>
        <Meta label={m.common_cost()}>
          <span className="app-data text-bone-dim">
            {money(run.costUsd, locale)} · {run.tokens.toLocaleString(locale)} tok
          </span>
        </Meta>
      </dl>

      {/* --------------------------------------------------- verdict banner */}
      {run.chainOk === false ? (
        <p className="border border-vermillion bg-vermillion/8 text-vermillion px-4 py-3 mb-6 flex items-start gap-3">
          <AlertTriangle className="size-4 mt-0.5 shrink-0" />
          <span>{m.run_verify_fail({ seq: String(run.divergesAt) })}</span>
        </p>
      ) : run.chainOk === true ? (
        <p className="border border-verdigris/50 text-verdigris px-4 py-3 mb-6">
          ✓ {m.run_verify_ok()}
        </p>
      ) : (
        <p className="border border-rule text-bone-faint px-4 py-3 mb-6">{m.run_verify_never()}</p>
      )}

      {/* --------------------------------------------------------- tabs */}
      <div className="flex gap-0 border-b border-copper-deep mb-6 overflow-x-auto" role="tablist">
        {(
          [
            ['trace', m.trace_tab()],
            ['timeline', m.run_timeline()],
            ['raw', m.run_raw()],
            ['verify', m.run_verify()],
          ] as [Tab, string][]
        ).map(([key, label]) => (
          <button
            key={key}
            type="button"
            role="tab"
            aria-selected={tab === key}
            onClick={() => setTab(key)}
            className={cn(
              'app-label relative px-4 py-3 transition-colors',
              tab === key ? 'text-copper' : 'text-bone-faint hover:text-bone',
            )}
          >
            {tab === key && (
              <span className="absolute inset-x-0 -bottom-px h-0.5 bg-copper" aria-hidden="true" />
            )}
            {label}
          </button>
        ))}
      </div>

      {tab === 'trace' && (
        <RunTrace
          definition={definition}
          steps={steps}
          trail={trail}
          loadStep={loadStep}
          live={run.state === 'running' || run.state === 'waiting_approval'}
        />
      )}

      <div
        className={cn(
          'grid xl:grid-cols-[minmax(0,1fr)_380px] gap-6 items-start',
          tab === 'trace' && 'hidden',
        )}
      >
        <div className="min-w-0">
          {tab === 'timeline' && (
            <Timeline events={events} selected={selected} onSelect={setSelected} />
          )}
          {tab === 'raw' && (
            <RawEvents events={events} selected={selected} onSelect={setSelected} />
          )}
          {tab === 'verify' && (
            <Panel
              label="trazium verify"
              meta={`${m.run_exit()} ${verification.exitCode}`}
              tone={verification.exitCode === 1 ? 'fail' : 'default'}
              bodyClassName="p-0"
            >
              <ul>
                {verification.checks.map((check) => (
                  <li
                    key={check.name}
                    className="flex items-start gap-4 px-4 py-4 border-b border-rule last:border-b-0"
                  >
                    <span
                      className={cn(
                        'app-data shrink-0',
                        check.verdict === 'pass' ? 'text-verdigris' : 'text-vermillion',
                      )}
                    >
                      {check.verdict === 'pass' ? '✓' : '✖'}
                    </span>
                    <span className="min-w-0">
                      <span
                        className={cn(
                          'app-data block',
                          check.verdict === 'pass' ? 'text-bone' : 'text-vermillion',
                        )}
                      >
                        {check.name}
                      </span>
                      <span className="text-bone-dim block mt-1">{check.detail}</span>
                    </span>
                  </li>
                ))}
              </ul>
              <p className="app-label text-bone-faint px-4 py-3 border-t border-rule">
                {m.run_checks({
                  passed: String(passed),
                  total: String(verification.checks.length),
                })}
              </p>
            </Panel>
          )}
        </div>

        <PayloadPanel event={selected} />
      </div>
    </>
  )
}

function Meta({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <div className="min-w-0">
      <dt className="app-label text-bone-faint">{label}</dt>
      <dd className="mt-2 truncate">{children}</dd>
    </div>
  )
}

/* ------------------------------------------------------------- timeline */

function Timeline({
  events,
  selected,
  onSelect,
}: {
  events: RunEvent[]
  selected: RunEvent | null
  onSelect: (e: RunEvent) => void
}) {
  const locale = getLocale()

  return (
    <ol className="relative">
      {/* The chain, drawn: a copper spine every entry hangs off. */}
      <span className="absolute left-[7px] top-2 bottom-2 w-px bg-copper-deep" aria-hidden="true" />
      {events.map((event) => {
        const diverged = Boolean(event.recomputedHash)
        const active = selected?.seq === event.seq
        return (
          <li key={event.seq} className="relative pl-8">
            <span
              className={cn(
                'absolute left-0 top-[18px] size-[15px] border bg-ink',
                diverged ? 'border-vermillion bg-vermillion/20' : 'border-copper-deep',
                active && !diverged && 'border-copper bg-copper/25',
              )}
              aria-hidden="true"
            />
            <button
              type="button"
              onClick={() => onSelect(event)}
              aria-current={active ? 'true' : undefined}
              className={cn(
                'w-full text-left border-b border-rule py-3 pr-3 transition-colors',
                active ? 'bg-copper/6' : 'hover:bg-rule/40',
                diverged && 'bg-vermillion/8',
              )}
            >
              <span className="flex items-baseline gap-3 flex-wrap">
                <span className={cn('app-data', diverged ? 'text-vermillion' : 'text-copper')}>
                  {event.seq}
                </span>
                <span className={cn('app-data', diverged ? 'text-vermillion' : 'text-bone')}>
                  {event.type}
                </span>
                <span className="app-micro text-bone-faint">{event.actor}</span>
                <span className="app-micro text-bone-faint ml-auto">
                  {relative(event.createdAt, locale)}
                </span>
              </span>
              {diverged && (
                <span className="app-micro text-vermillion block mt-2">
                  {m.run_tampered_note()}
                </span>
              )}
            </button>
          </li>
        )
      })}
    </ol>
  )
}

/* ----------------------------------------------------------- raw events */

function RawEvents({
  events,
  selected,
  onSelect,
}: {
  events: RunEvent[]
  selected: RunEvent | null
  onSelect: (e: RunEvent) => void
}) {
  return (
    <Table>
      <thead>
        <tr>
          <Th className="w-px">seq</Th>
          <Th>event_type</Th>
          <Th className="hidden lg:table-cell">actor</Th>
          <Th className="hidden xl:table-cell">prev_hash</Th>
          <Th>event_hash</Th>
        </tr>
      </thead>
      <tbody>
        {events.map((event) => {
          const diverged = Boolean(event.recomputedHash)
          return (
            <tr
              key={event.seq}
              onClick={() => onSelect(event)}
              className={cn(
                'cursor-pointer transition-colors',
                diverged ? 'bg-vermillion/8' : 'hover:bg-copper/5',
                selected?.seq === event.seq && !diverged && 'bg-copper/6',
              )}
            >
              <Td className={diverged ? 'text-vermillion' : 'text-copper'}>{event.seq}</Td>
              <Td className={diverged ? 'text-vermillion' : 'text-bone'}>{event.type}</Td>
              <Td className="hidden lg:table-cell text-bone-faint">{event.actor}</Td>
              <Td className="hidden xl:table-cell text-bone-faint">{event.prevHash}</Td>
              <Td className="align-top">
                <span className={diverged ? 'text-vermillion' : 'text-bone-dim'}>
                  {event.eventHash}
                </span>
                {event.recomputedHash && (
                  <span className="block text-vermillion/75">
                    ↳ recomputed {event.recomputedHash}
                  </span>
                )}
              </Td>
            </tr>
          )
        })}
      </tbody>
    </Table>
  )
}

/* --------------------------------------------------------------- payload */

function PayloadPanel({ event }: { event: RunEvent | null }) {
  const locale = getLocale()

  if (!event) {
    return (
      <Panel label={m.run_payload_stored()}>
        <p className="text-bone-faint">{m.run_select_event()}</p>
      </Panel>
    )
  }

  return (
    <Panel
      label={`seq ${event.seq}`}
      meta={event.type}
      tone={event.recomputedHash ? 'fail' : 'default'}
      className="xl:sticky xl:top-[73px]"
      bodyClassName="p-0"
    >
      <dl className="px-4 py-3 border-b border-rule grid grid-cols-[auto_minmax(0,1fr)] gap-x-4 gap-y-2">
        <dt className="app-label text-bone-faint">payload</dt>
        <dd className="app-data text-bone-dim truncate">{event.payloadHash}</dd>
        <dt className="app-label text-bone-faint">size</dt>
        <dd className="app-data text-bone-dim">{bytes(event.payloadBytes, locale)}</dd>
        <dt className="app-label text-bone-faint">at</dt>
        <dd className="app-data text-bone-dim truncate">{absolute(event.createdAt, locale)}</dd>
      </dl>
      <Code code={JSON.stringify(event.payload ?? {}, null, 2)} lang="json" />
      <p className="app-micro text-bone-faint px-4 py-3 border-t border-rule">
        {m.run_payload_stored()}
      </p>
    </Panel>
  )
}
