import { useDebouncedValue } from '@tanstack/react-pacer'
import { useNavigate } from '@tanstack/react-router'
import { Search } from 'lucide-react'
import { useEffect, useState } from 'react'
import { RunsTable } from '#/components/runs-table'
import { Btn, Empty, PageHeader, Select } from '#/components/ui'
import { getSlots, listEnvironments, listRuns, listWorkflows, type Scope } from '#/lib/api/client'
import type { RunState } from '#/lib/api/types'
import { count } from '#/lib/format'
import { RANGE_KEYS, type RangeKey } from '#/lib/range'
import { m } from '#/paraglide/messages'
import { getLocale } from '#/paraglide/runtime'

export type RunsSearch = {
  workflow?: string
  env?: string
  state?: string
  q?: string
  range?: RangeKey
  from?: string
  to?: string
}

const RANGE_LABEL: Record<RangeKey, () => string> = {
  '24h': m.range_24h,
  '3d': m.range_3d,
  '7d': m.range_7d,
  '30d': m.range_30d,
  all: m.range_all,
  custom: m.range_custom,
}

const STATES: RunState[] = [
  'running',
  'waiting_approval',
  'completed',
  'failed',
  'cancelled',
  'pending',
]

const STATE_LABEL: Record<RunState, () => string> = {
  running: m.state_running,
  waiting_approval: m.state_waiting_approval,
  paused: m.state_paused,
  completed: m.state_completed,
  failed: m.state_failed,
  cancelled: m.state_cancelled,
  pending: m.state_pending,
}

/* Both route twins import this one validator, so their search params cannot
   drift apart. */
export const validateRunsSearch = (s: Record<string, unknown>): RunsSearch => ({
  workflow: typeof s.workflow === 'string' ? s.workflow : undefined,
  env: typeof s.env === 'string' ? s.env : undefined,
  state: typeof s.state === 'string' ? s.state : undefined,
  q: typeof s.q === 'string' ? s.q : undefined,
  range: RANGE_KEYS.includes(s.range as RangeKey) ? (s.range as RangeKey) : undefined,
  from: typeof s.from === 'string' ? s.from : undefined,
  to: typeof s.to === 'string' ? s.to : undefined,
})

export async function loadRuns(scope: Scope, deps: RunsSearch) {
  return {
    runs: await listRuns(
      {
        workflow: deps.workflow,
        env: deps.env,
        state: deps.state,
        search: deps.q,
        range: deps.range,
        from: deps.from,
        to: deps.to,
      },
      scope,
    ),
    workflows: await listWorkflows(scope),
    environments: await listEnvironments(),
    /* The queue's own numbers. Best-effort: a header counter is not worth
       failing a page over, and a signed-out visitor still gets the list. */
    slots: await getSlots().catch(() => null),
  }
}

export function RunsScreen({
  runs,
  workflows,
  environments,
  slots,
  search,
}: Awaited<ReturnType<typeof loadRuns>> & { search: RunsSearch }) {
  /* Search-only navigation resolves against the current location, so the one
     screen serves both the org and the project twin — which is why it is typed
     against neither: the cast trades the router's per-route search typing for
     a screen that cannot know its route id. */
  const navigate = useNavigate() as (opts: {
    search: true | ((prev: RunsSearch) => RunsSearch)
    replace?: boolean
  }) => Promise<void>
  const locale = getLocale()

  const set = (patch: RunsSearch) =>
    navigate({ search: (prev) => ({ ...prev, ...patch }), replace: true })

  /* Typing drives a router navigation and a loader run, so the field is local
     and the URL catches up once you pause. */
  const [draftQuery, setDraftQuery] = useState(search.q ?? '')
  const [debouncedQuery] = useDebouncedValue(draftQuery, { wait: 250 })

  // biome-ignore lint/correctness/useExhaustiveDependencies: `debouncedQuery` is the trigger; depending on `search` or `set` would push a URL update on every render
  useEffect(() => {
    if ((search.q ?? '') !== debouncedQuery) set({ q: debouncedQuery || undefined })
  }, [debouncedQuery])

  useEffect(() => {
    setDraftQuery(search.q ?? '')
  }, [search.q])

  const range = search.range ?? 'all'
  const filtered = Boolean(
    search.workflow || search.env || search.state || search.q || search.range,
  )

  return (
    <>
      <PageHeader
        title={m.runs_title()}
        subtitle={m.runs_subtitle()}
        actions={
          <span className="flex items-center gap-4">
            {/* What the queue is doing, in the numbers the limiter enforces:
                a person who sees "3/3 running" knows why the next run waits,
                without anyone having to explain concurrency to them. */}
            {slots ? (
              <span className="app-data text-bone-faint">
                {slots.queued > 0 ? `${slots.queued} queued · ` : ''}
                <span className={slots.running >= slots.concurrency ? 'text-copper' : undefined}>
                  {slots.running}/{slots.concurrency}
                </span>{' '}
                running
              </span>
            ) : null}
            <span className="app-label text-bone-faint">
              {m.runs_count({ count: count(runs.length, locale) })}
            </span>
          </span>
        }
      />

      <div className="flex flex-wrap items-center gap-3 mb-6">
        <div className="flex items-center gap-2 border-b border-rule focus-within:border-copper transition-colors min-w-[260px] flex-1 max-w-md">
          <Search className="size-4 text-bone-faint shrink-0" />
          <input
            type="search"
            value={draftQuery}
            onChange={(e) => setDraftQuery(e.target.value)}
            placeholder={m.runs_search()}
            aria-label={m.runs_search()}
            className="w-full bg-transparent text-bone py-2 placeholder:text-bone-faint focus:outline-none"
          />
        </div>

        <Select
          value={range}
          onChange={(e) =>
            set({
              range: e.target.value === 'all' ? undefined : (e.target.value as RangeKey),
            })
          }
          aria-label={m.runs_range()}
          title={m.runs_range_hint()}
        >
          {RANGE_KEYS.map((key) => (
            <option key={key} value={key}>
              {RANGE_LABEL[key]()}
            </option>
          ))}
        </Select>

        {/* Native date inputs: the browser already localises, validates and
            offers a picker, and none of that has to be maintained here. */}
        {range === 'custom' && (
          <span className="flex items-center gap-2">
            <label className="app-label text-bone-faint">
              <span className="sr-only">{m.common_from()}</span>
              <input
                type="date"
                value={search.from ?? ''}
                onChange={(e) => set({ from: e.target.value || undefined })}
                className="bg-ink-raised text-bone-dim border border-rule px-3 py-2 focus:outline-none focus:border-copper transition-colors"
              />
            </label>
            <span className="app-label text-bone-faint">—</span>
            <label className="app-label text-bone-faint">
              <span className="sr-only">{m.common_to()}</span>
              <input
                type="date"
                value={search.to ?? ''}
                onChange={(e) => set({ to: e.target.value || undefined })}
                className="bg-ink-raised text-bone-dim border border-rule px-3 py-2 focus:outline-none focus:border-copper transition-colors"
              />
            </label>
          </span>
        )}

        <Select
          value={search.workflow ?? 'all'}
          onChange={(e) =>
            set({
              workflow: e.target.value === 'all' ? undefined : e.target.value,
            })
          }
          aria-label={m.common_workflow()}
        >
          <option value="all">
            {m.common_workflow()} · {m.common_all()}
          </option>
          {workflows.map((w) => (
            <option key={w.slug} value={w.slug}>
              {w.name}
            </option>
          ))}
        </Select>

        <Select
          value={search.env ?? 'all'}
          onChange={(e) => set({ env: e.target.value === 'all' ? undefined : e.target.value })}
          aria-label={m.common_environment()}
        >
          <option value="all">{m.env_all()}</option>
          {environments
            .filter((e) => e.kind !== 'draft')
            .map((e) => (
              <option key={e.slug} value={e.slug}>
                {e.name}
              </option>
            ))}
        </Select>

        <Select
          value={search.state ?? 'all'}
          onChange={(e) =>
            set({
              state: e.target.value === 'all' ? undefined : e.target.value,
            })
          }
          aria-label={m.common_state()}
        >
          <option value="all">
            {m.common_state()} · {m.common_all()}
          </option>
          {STATES.map((s) => (
            <option key={s} value={s}>
              {STATE_LABEL[s]()}
            </option>
          ))}
        </Select>

        {filtered && (
          <Btn
            variant="quiet"
            size="sm"
            onClick={() => navigate({ search: () => ({}), replace: true })}
          >
            {m.common_clear_filters()}
          </Btn>
        )}
      </div>

      {runs.length === 0 ? (
        <Empty title={m.runs_empty()} hint={m.runs_empty_hint()} />
      ) : (
        <RunsTable runs={runs} />
      )}
    </>
  )
}
