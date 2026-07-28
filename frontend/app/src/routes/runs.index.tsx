import { useEffect, useState } from 'react'
import { createFileRoute, useNavigate } from '@tanstack/react-router'
import { useDebouncedValue } from '@tanstack/react-pacer'
import { Search } from 'lucide-react'
import { listEnvironments, listRuns, listWorkflows } from '#/lib/api/client'
import { RunsTable } from '#/components/runs-table'
import { Btn, Empty, PageHeader, Select } from '#/components/ui'
import { count } from '#/lib/format'
import { m } from '#/paraglide/messages'
import { getLocale } from '#/paraglide/runtime'
import type { RunState } from '#/lib/api/types'

type Search = { workflow?: string; env?: string; state?: string; q?: string }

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
  completed: m.state_completed,
  failed: m.state_failed,
  cancelled: m.state_cancelled,
  pending: m.state_pending,
}

export const Route = createFileRoute('/runs/')({
  validateSearch: (s: Record<string, unknown>): Search => ({
    workflow: typeof s.workflow === 'string' ? s.workflow : undefined,
    env: typeof s.env === 'string' ? s.env : undefined,
    state: typeof s.state === 'string' ? s.state : undefined,
    q: typeof s.q === 'string' ? s.q : undefined,
  }),
  loaderDeps: ({ search }) => search,
  loader: async ({ deps }) => ({
    runs: await listRuns({
      workflow: deps.workflow,
      env: deps.env,
      state: deps.state,
      search: deps.q,
    }),
    workflows: await listWorkflows(),
    environments: await listEnvironments(),
  }),
  component: Runs,
})

function Runs() {
  const { runs, workflows, environments } = Route.useLoaderData()
  const search = Route.useSearch()
  const navigate = useNavigate({ from: Route.fullPath })
  const locale = getLocale()

  const set = (patch: Search) =>
    navigate({ search: (prev) => ({ ...prev, ...patch }), replace: true })

  /* Typing drives a router navigation and a loader run, so the field is local
     and the URL catches up once you pause. */
  const [draftQuery, setDraftQuery] = useState(search.q ?? '')
  const [debouncedQuery] = useDebouncedValue(draftQuery, { wait: 250 })

  useEffect(() => {
    if ((search.q ?? '') !== debouncedQuery) set({ q: debouncedQuery || undefined })
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [debouncedQuery])

  useEffect(() => {
    setDraftQuery(search.q ?? '')
  }, [search.q])

  const filtered = Boolean(search.workflow || search.env || search.state || search.q)

  return (
    <>
      <PageHeader
        title={m.runs_title()}
        subtitle={m.runs_subtitle()}
        actions={<span className="app-label text-bone-faint">{m.runs_count({ count: count(runs.length, locale) })}</span>}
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
          value={search.workflow ?? 'all'}
          onChange={(e) => set({ workflow: e.target.value === 'all' ? undefined : e.target.value })}
          aria-label={m.common_workflow()}
        >
          <option value="all">{m.common_workflow()} · {m.common_all()}</option>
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
          onChange={(e) => set({ state: e.target.value === 'all' ? undefined : e.target.value })}
          aria-label={m.common_state()}
        >
          <option value="all">{m.common_state()} · {m.common_all()}</option>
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
            onClick={() => navigate({ search: {}, replace: true })}
          >
            {m.common_cancel()}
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
