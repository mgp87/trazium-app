import { Link, useNavigate } from '@tanstack/react-router'
import { AlertTriangle, ArrowLeft, RotateCcw, ShieldCheck } from 'lucide-react'
import { useCallback, useEffect, useMemo, useState } from 'react'
import { AgentSpend } from '#/components/agent-spend'
import { Code } from '#/components/code'
import { ExportEvidence } from '#/components/export-evidence'
import { RunControls } from '#/components/run-controls'
import { RunTrace } from '#/components/run-trace'
import { SaveCassette } from '#/components/save-cassette'
import { Btn, Hash, PageHeader, Panel, StateStamp, Table, Td, Th } from '#/components/ui'
import { type AgentRun, agentTurns } from '#/lib/agent'
import {
  getDefinition,
  getPayload,
  getRun,
  getStepDetail,
  listEvents,
  listReplays,
  replayRun,
  verifyRun,
} from '#/lib/api/client'
import type { RunEvent, StepState } from '#/lib/api/types'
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
    /* Both directions of the replay link: this run's second attempts, and the
       run it was itself an attempt at. Somebody arriving at either end of that
       pair has to be able to reach the other. */
    replays: await listReplays(runId),
  }
}

type Tab = 'trace' | 'timeline' | 'raw' | 'verify'

export function RunDetailScreen({
  run,
  events,
  verification,
  definition,
  replays,
}: Awaited<ReturnType<typeof loadRunDetail>>) {
  const space = useSpace()
  const locale = getLocale()
  const [tab, setTab] = useState<Tab>('trace')

  /* State is folded from the events and handed to the trace as a separate
     array. The component never sees a run, only a graph and a state per node. */
  const steps = useMemo(() => stepStates(run, definition, events), [run, definition, events])
  const trail = useMemo(() => edgeTrail(definition, steps), [definition, steps])
  const loadStep = useCallback((node: string) => getStepDetail(run.id, node), [run.id])
  const navigate = useNavigate()
  const [replaying, setReplaying] = useState(false)

  /* Replaying leaves this run alone and opens the new one. The failure stays
     in the log exactly as it happened; what the second attempt did not run
     again, it carries. */
  const replay = useCallback(
    async (fromSeq: number) => {
      setReplaying(true)
      try {
        const child = await replayRun(run.id, fromSeq)
        const to = space.runDetail(child.id)
        await navigate({ to: to.to, params: to.params as never })
      } finally {
        setReplaying(false)
      }
    },
    [navigate, run.id, space],
  )

  /* The step a person almost always means. A failed run has one obvious place
     to start again from, and making them find its seq first would be a puzzle
     rather than a feature. */
  const brokeAt = useMemo(() => events.find((e) => e.type === 'step.failed')?.seq ?? null, [events])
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
            {brokeAt !== null && (
              <Btn size="sm" variant="ghost" disabled={replaying} onClick={() => replay(brokeAt)}>
                <RotateCcw className="size-3.5" />
                {m.run_replay()}
              </Btn>
            )}
            <RunControls run={run} />
            {run.state === 'completed' && <SaveCassette runId={run.id} />}
            <ExportEvidence id={run.id} />
            <Btn size="sm" variant="primary">
              <ShieldCheck className="size-3.5" />
              {m.run_verify_run()}
            </Btn>
          </>
        }
      />

      {/* --------------------------------------------------- attempts strip */}
      {/* Both ends of a replay reach the other. A person looking at a second
          attempt has to be able to read the failure it came from, and a person
          looking at the failure has to know one was made. */}
      {(run.parentRunId || replays.length > 0) && (
        <p className="app-micro text-bone-faint border-l-2 border-copper-deep bg-ink-deep px-4 py-3 mb-6 flex flex-wrap items-baseline gap-x-4 gap-y-1">
          {run.parentRunId && (
            <span>
              {m.run_replay_of()} <RunLink id={run.parentRunId} />
              {run.resumedFrom !== null && <> · seq {run.resumedFrom}</>}
            </span>
          )}
          {replays.map((attempt) => (
            <span key={attempt.id}>
              {m.run_replayed_as()} <RunLink id={attempt.id} /> · {attempt.state}
            </span>
          ))}
        </p>
      )}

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
          onReplay={replay}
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
            <Timeline
              events={events}
              steps={steps}
              selected={selected}
              onSelect={setSelected}
              onReplay={replay}
              replaying={replaying}
            />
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

function RunLink({ id }: { id: string }) {
  const space = useSpace()
  const to = space.runDetail(id)
  return (
    <Link to={to.to} params={to.params as never} className="app-data text-copper hover:underline">
      {id.slice(0, 8)}
    </Link>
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

/**
 * The run as steps, in the order the chain records them.
 *
 * The raw tab already lists every event; this one answers the question a
 * person actually arrives with — "which step, how long, and what went in?".
 * Events are grouped into the step that owns them, so the failure and the
 * model call that led to it sit under one heading rather than scattered
 * through two hundred rows.
 *
 * Grouping is by contiguous run of the same node rather than by a lookup:
 * a step that ran twice — an agent looping, a run resumed — shows twice, in
 * the places it happened. Folding those together would be a tidier list about
 * a different execution.
 */
function Timeline({
  events,
  steps,
  selected,
  onSelect,
  onReplay,
  replaying,
}: {
  events: RunEvent[]
  steps: StepState[]
  selected: RunEvent | null
  onSelect: (e: RunEvent) => void
  /** Start a second attempt from this step's first chain position. */
  onReplay: (fromSeq: number) => void
  replaying: boolean
}) {
  const locale = getLocale()
  const phases = useMemo(() => new Map(steps.map((s) => [s.node, s.phase])), [steps])
  const groups = useMemo(() => groupByStep(events), [events])

  return (
    <ol className="relative">
      {/* The chain, drawn: a copper spine every entry hangs off. */}
      <span className="absolute left-[7px] top-2 bottom-2 w-px bg-copper-deep" aria-hidden="true" />
      {groups.map((group) => {
        const diverged = group.events.some((e) => Boolean(e.recomputedHash))
        const phase = group.node ? phases.get(group.node) : undefined
        const tone =
          diverged || group.failed
            ? 'bad'
            : group.completed
              ? 'ok'
              : phase === 'waiting_approval'
                ? 'wait'
                : 'default'

        return (
          <li key={`${group.node ?? 'run'}-${group.events[0].seq}`} className="relative pl-8 mb-4">
            <span
              className={cn(
                'absolute left-0 top-[10px] size-[15px] border bg-ink',
                tone === 'bad'
                  ? 'border-vermillion bg-vermillion/20'
                  : tone === 'ok'
                    ? 'border-verdigris'
                    : 'border-copper-deep',
              )}
              aria-hidden="true"
            />

            <div className="flex items-baseline gap-3 flex-wrap border-b border-copper-deep pb-1.5">
              <span
                className={cn(
                  'app-data',
                  tone === 'bad' ? 'text-vermillion' : group.node ? 'text-bone' : 'text-bone-faint',
                )}
              >
                {group.node ?? m.run_timeline()}
              </span>
              {group.durationMs !== null && (
                <span className="app-micro text-bone-faint">
                  {duration(group.durationMs, locale)}
                </span>
              )}
              {group.tokens !== null && (
                <span className="app-micro text-bone-faint">{group.tokens} tok</span>
              )}
              <span className="app-micro text-bone-faint ml-auto">
                {relative(group.events[0].createdAt, locale)}
              </span>
              {/* Per step, because "run it again from here" is a question about
                  one step and the seq that answers it is the one this group
                  starts at. A run-level event is nobody's step. */}
              {group.node && (
                <button
                  type="button"
                  disabled={replaying}
                  onClick={() => onReplay(group.events[0].seq)}
                  className="app-micro text-bone-faint hover:text-copper transition-colors disabled:opacity-50"
                >
                  {m.run_replay_here()}
                </button>
              )}
            </div>

            {/* An agent's turns rather than its raw events: what it thought,
                what it reached for, and what came back — which is the question
                somebody opens an agent step to ask. The events are still in
                the Raw tab, unfolded. */}
            {group.agent ? (
              <AgentTurns agent={group.agent} selected={selected} onSelect={onSelect} />
            ) : (
              <ul>
                {group.events.map((event) => {
                  const bad = Boolean(event.recomputedHash) || event.type.endsWith('.failed')
                  const active = selected?.seq === event.seq
                  return (
                    <li key={event.seq}>
                      <button
                        type="button"
                        onClick={() => onSelect(event)}
                        aria-current={active ? 'true' : undefined}
                        className={cn(
                          'w-full text-left border-b border-rule py-2 pr-3 transition-colors',
                          active ? 'bg-copper/6' : 'hover:bg-rule/40',
                          bad && 'bg-vermillion/8',
                        )}
                      >
                        <span className="flex items-baseline gap-3 flex-wrap">
                          <span className={cn('app-data', bad ? 'text-vermillion' : 'text-copper')}>
                            {event.seq}
                          </span>
                          <span className={cn('app-data', bad ? 'text-vermillion' : 'text-bone')}>
                            {event.type}
                          </span>
                          <span className="app-micro text-bone-faint">{event.actor}</span>
                          <span className="app-micro text-bone-faint ml-auto">
                            {bytes(event.payloadBytes, locale)}
                          </span>
                        </span>
                        {event.recomputedHash && (
                          <span className="app-micro text-vermillion block mt-2">
                            {m.run_tampered_note()}
                          </span>
                        )}
                      </button>
                    </li>
                  )
                })}
              </ul>
            )}
          </li>
        )
      })}
    </ol>
  )
}

/* ---------------------------------------------------------- agent turns */

/**
 * One agent step, turn by turn.
 *
 * Five iterations have to be readable at a glance, so a turn is one line of
 * what the model said and one line of what it did. The exact arguments and the
 * exact result are a click away rather than on the page: they are payloads,
 * they can be megabytes, and the panel that shows them already knows how to
 * fetch one that spilled to the store.
 */
function AgentTurns({
  agent,
  selected,
  onSelect,
}: {
  agent: AgentRun
  selected: RunEvent | null
  onSelect: (e: RunEvent) => void
}) {
  return (
    <>
      <AgentSpend agent={agent} />
      <ol>
        {agent.turns.map((turn) => {
          const active = turn.decision.seq === selected?.seq
          return (
            <li key={turn.decision.seq} className="border-b border-rule py-3">
              <div className="flex items-baseline gap-3 flex-wrap">
                <button
                  type="button"
                  onClick={() => onSelect(turn.decision)}
                  className={cn('app-data shrink-0', active ? 'text-copper' : 'text-bone-faint')}
                  aria-current={active ? 'true' : undefined}
                >
                  {turn.iteration}
                </button>
                <p className="text-bone-dim min-w-0 flex-1">
                  {turn.text || <span className="text-bone-faint">{m.agent_said_nothing()}</span>}
                  {turn.truncated && (
                    <span className="app-micro text-bone-faint"> {m.agent_truncated()}</span>
                  )}
                </p>
                {turn.tokensSpent !== null && (
                  <span className="app-micro text-bone-faint shrink-0">{turn.tokensSpent} tok</span>
                )}
              </div>

              {turn.tool ? (
                <div className="flex items-baseline gap-3 flex-wrap mt-2 pl-6">
                  <span
                    className={cn('app-data', turn.toolFailed ? 'text-vermillion' : 'text-bone')}
                  >
                    → {turn.tool}
                  </span>
                  {turn.toolInput && (
                    <PayloadLink
                      event={turn.toolInput}
                      label={m.trace_input()}
                      selected={selected}
                      onSelect={onSelect}
                    />
                  )}
                  {turn.toolOutput && (
                    <PayloadLink
                      event={turn.toolOutput}
                      label={turn.toolFailed ? m.trace_failed() : m.trace_output()}
                      selected={selected}
                      onSelect={onSelect}
                    />
                  )}
                </div>
              ) : (
                <p className="app-micro text-bone-faint mt-2 pl-6">{m.agent_answered()}</p>
              )}
            </li>
          )
        })}

        {agent.answer !== null && (
          <li className="py-3">
            <p className="app-label text-bone-faint mb-1.5">{m.agent_answer()}</p>
            <p className="text-bone">{agent.answer}</p>
          </li>
        )}
        {agent.error !== null && (
          <li className="py-3">
            <p className="app-data text-vermillion">{agent.error}</p>
          </li>
        )}
      </ol>
    </>
  )
}

/** A payload one click away, shown in the panel that knows how to fetch it. */
function PayloadLink({
  event,
  label,
  selected,
  onSelect,
}: {
  event: RunEvent
  label: string
  selected: RunEvent | null
  onSelect: (e: RunEvent) => void
}) {
  return (
    <button
      type="button"
      onClick={() => onSelect(event)}
      aria-current={selected?.seq === event.seq ? 'true' : undefined}
      className={cn(
        'app-micro transition-colors',
        selected?.seq === event.seq ? 'text-copper' : 'text-bone-faint hover:text-copper',
      )}
    >
      {label}
    </button>
  )
}

/** The chain range each agent step covers, tool calls included. */
function agentSpans(events: RunEvent[]): Array<{ node: string; from: number; to: number }> {
  const agents = new Set(
    events.filter((e) => e.type === 'agent.decision' && e.node).map((e) => e.node as string),
  )

  return [...agents].map((node) => {
    const own = events.filter((e) => e.node === node)
    const started = own.find((e) => e.type === 'step.started')
    const ended = [...own]
      .reverse()
      .find((e) => e.type === 'step.completed' || e.type === 'step.failed')
    return {
      node,
      from: started?.seq ?? own[0].seq,
      /* Still going: everything after it so far is this agent's, because a
         tool call is the only thing that could be there. */
      to: ended?.seq ?? Number.POSITIVE_INFINITY,
    }
  })
}

type StepGroup = {
  node: string | null
  events: RunEvent[]
  /** The turns, when this step is an agent. */
  agent: AgentRun | null
  durationMs: number | null
  /** Summed across this step's `llm.called` events, or null if it made none. */
  tokens: number | null
  completed: boolean
  failed: boolean
}

/**
 * Consecutive events of the same step, in chain order.
 *
 * An agent's tools are nodes of the same workflow, run by the same code, so
 * their events land between the agent's own — and grouping strictly by node
 * would scatter one agent across a dozen alternating headings. Everything
 * inside an agent's span belongs to the agent; the turns view puts each tool
 * call back beside the decision that asked for it.
 */
function groupByStep(events: RunEvent[]): StepGroup[] {
  const groups: StepGroup[] = []
  const spans = agentSpans(events)

  for (const event of events) {
    const span = spans.find((s) => event.seq >= s.from && event.seq <= s.to)
    const owner = span ? span.node : (event.node ?? null)
    const last = groups[groups.length - 1]
    if (last && last.node === owner) last.events.push(event)
    else
      groups.push({
        node: owner,
        events: [event],
        agent: null,
        durationMs: null,
        tokens: null,
        completed: false,
        failed: false,
      })
  }

  for (const group of groups) {
    group.agent = group.node ? agentTurns(events, group.node) : null
    const first = group.events[0]
    const last = group.events[group.events.length - 1]
    group.completed = group.events.some((e) => e.type === 'step.completed')
    group.failed = group.events.some((e) => e.type === 'step.failed' || e.type === 'run.failed')
    /* A step still running has a start and no end; showing the time so far
       would be a number that changes meaning the moment it finishes. */
    group.durationMs =
      group.completed || group.failed
        ? Date.parse(last.createdAt) - Date.parse(first.createdAt)
        : null
    group.tokens = group.events.reduce<number | null>((total, e) => {
      if (e.type !== 'llm.called') return total
      const spent = ['input_tokens', 'output_tokens'].reduce((sum, key) => {
        const n = e.payload?.[key]
        return typeof n === 'number' ? sum + n : sum
      }, 0)
      return spent === 0 ? total : (total ?? 0) + spent
    }, null)
  }

  return groups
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

/**
 * The selected event's payload.
 *
 * Above the inline limit the event carries only a hash and the bytes live in
 * the store — so the panel fetches those rather than rendering the `{}` that a
 * missing payload would otherwise look exactly like. Content addressed, so
 * what comes back is what the event hashed or nothing at all.
 */
function PayloadPanel({ event }: { event: RunEvent | null }) {
  const locale = getLocale()
  const [spilled, setSpilled] = useState<Record<string, unknown> | null>(null)
  const [failed, setFailed] = useState(false)
  const hash = event && !event.payload && event.payloadBytes > 0 ? event.payloadHash : null

  useEffect(() => {
    setSpilled(null)
    setFailed(false)
    if (!hash) return
    let live = true
    getPayload(hash)
      .then((body) => live && setSpilled(body))
      .catch(() => live && setFailed(true))
    return () => {
      live = false
    }
  }, [hash])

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
      {failed ? (
        <p className="app-micro text-vermillion px-4 py-4">{m.run_payload_unavailable()}</p>
      ) : hash && !spilled ? (
        <p className="app-micro text-bone-faint px-4 py-4">{m.trace_loading()}</p>
      ) : (
        <Code code={JSON.stringify(event.payload ?? spilled ?? {}, null, 2)} lang="json" />
      )}
      <p className="app-micro text-bone-faint px-4 py-3 border-t border-rule">
        {m.run_payload_stored()}
      </p>
    </Panel>
  )
}
