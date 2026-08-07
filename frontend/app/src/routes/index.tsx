import { createFileRoute, Link } from '@tanstack/react-router'
import { AlertTriangle, ArrowRight, Info } from 'lucide-react'
import { ActivityStrip } from '#/components/activity-strip'
import { RunsTable } from '#/components/runs-table'
import { Empty, Metric, PageHeader, Panel, Stamp } from '#/components/ui'
import { getActivity, getOverview, listApprovals, listProjects, listRuns } from '#/lib/api/client'
import { count, money, waiting } from '#/lib/format'
import { useProjectScope } from '#/lib/scope'
import { m } from '#/paraglide/messages'
import { getLocale } from '#/paraglide/runtime'

export const Route = createFileRoute('/')({
  loader: async () => {
    const runs = await listRuns()
    return {
      stats: await getOverview(),
      activity: await getActivity(),
      recent: runs.slice(0, 8),
      approvals: await listApprovals(),
      diverged: runs.filter((r) => r.chainOk === false),
      projects: await listProjects(),
    }
  },
  component: Overview,
})

function Overview() {
  const { stats, activity, recent, approvals, diverged, projects } = Route.useLoaderData()
  const locale = getLocale()

  /* The subtitle names whose record this is. "Everything this organisation
     ran" over a project-scoped page contradicted the menu one glance away. */
  const scope = useProjectScope()
  const project = projects.find((p) => p.id === scope)

  return (
    <>
      <PageHeader
        title={m.overview_title()}
        subtitle={
          project ? m.overview_subtitle_scoped({ project: project.name }) : m.overview_subtitle()
        }
      />

      {/* What the page is, before the numbers. An operator landing here for the
          first time should not have to infer what a divergence is from a zero. */}
      <details className="border border-rule bg-ink-raised mb-8" open={false}>
        <summary className="app-label text-bone-faint px-4 py-3 flex items-center gap-2 hover:text-copper transition-colors">
          <Info className="size-3.5" />
          {m.overview_reading()}
        </summary>
        <p className="text-bone-dim px-4 pb-4 max-w-[76ch]">{m.overview_reading_body()}</p>
      </details>

      {/* The register's own summary line, not a grid of stat cards. */}
      <div className="grid grid-cols-2 md:grid-cols-3 xl:grid-cols-6 gap-x-6 gap-y-8 border-y border-rule py-6 mb-10">
        <Metric
          label={m.overview_runs24h()}
          value={count(stats.runs24h, locale)}
          explain={m.overview_explain_runs24h()}
          to="/runs"
          search={{ range: '24h' }}
        />
        <Metric
          label={m.overview_failures24h()}
          value={count(stats.failures24h, locale)}
          tone={stats.failures24h > 0 ? 'bad' : 'default'}
          explain={m.overview_explain_failures24h()}
          to="/runs"
          search={{ range: '24h', state: 'failed' }}
        />
        <Metric
          label={m.overview_awaiting()}
          value={count(stats.awaitingApproval, locale)}
          tone={stats.awaitingApproval > 0 ? 'copper' : 'default'}
          explain={m.overview_explain_awaiting()}
          to="/approvals"
        />
        <Metric
          label={m.overview_verified()}
          value={count(stats.verified, locale)}
          tone="ok"
          explain={m.overview_explain_verified()}
          to="/runs"
        />
        <Metric
          label={m.overview_divergences()}
          value={count(stats.divergences, locale)}
          tone={stats.divergences > 0 ? 'bad' : 'ok'}
          explain={m.overview_explain_divergences()}
          to="/logs"
        />
        <Metric
          label={m.overview_spend()}
          value={money(stats.spendUsd30d, locale)}
          explain={m.overview_explain_spend()}
          to="/usage"
        />
      </div>

      {/* --------------------------------------------------- attention */}
      <section className="mb-10">
        <h2 className="app-label text-bone-faint pb-3 border-b border-copper-deep mb-4">
          {m.overview_attention()}
        </h2>

        {diverged.length === 0 ? (
          <p className="text-bone-dim max-w-[68ch]">{m.overview_attention_empty()}</p>
        ) : (
          <Panel
            tone="fail"
            label={
              <span className="inline-flex items-center gap-2">
                <AlertTriangle className="size-3.5" />
                chain.walk
              </span>
            }
            meta={`${m.run_exit()} 1`}
            bodyClassName="p-0"
          >
            <p className="text-vermillion px-4 py-4 border-b border-rule max-w-[68ch]">
              {m.overview_divergence_alert({ count: diverged.length })}
            </p>
            <ul>
              {diverged.map((run) => (
                <li key={run.id} className="border-b border-rule last:border-b-0">
                  <Link
                    to="/runs/$runId"
                    params={{ runId: run.id }}
                    className="flex flex-wrap items-center gap-x-4 gap-y-1 px-4 py-3 hover:bg-vermillion/8 transition-colors"
                  >
                    <span className="app-data text-vermillion">{run.id.slice(0, 8)}</span>
                    <Stamp tone="bad">seq {run.divergesAt}</Stamp>
                    <ArrowRight className="size-4 text-bone-faint shrink-0 ml-auto" />
                    <span className="text-bone-dim truncate min-w-0 basis-full sm:basis-auto sm:flex-1 sm:order-none order-last">
                      {run.workflowName}
                    </span>
                  </Link>
                </li>
              ))}
            </ul>
          </Panel>
        )}
      </section>

      {/* ------------------------------------------- activity + approvals */}
      <div className="grid lg:grid-cols-[minmax(0,7fr)_minmax(0,5fr)] gap-6 mb-10">
        <Panel label={m.overview_activity()}>
          <ActivityStrip data={activity} />
        </Panel>

        <Panel
          label={m.nav_approvals()}
          meta={count(approvals.length, locale)}
          actions={
            <Link to="/approvals" className="app-label text-copper hover:text-copper-bright">
              {m.approvals_open()}
            </Link>
          }
          bodyClassName="p-0"
        >
          {approvals.length === 0 ? (
            <p className="text-bone-faint p-4">{m.approvals_empty()}</p>
          ) : (
            <ul className="max-h-[228px] overflow-y-auto">
              {approvals.slice(0, 6).map((a) => (
                <li key={a.runId} className="border-b border-rule last:border-b-0">
                  <Link
                    to="/runs/$runId"
                    params={{ runId: a.runId }}
                    className="flex items-baseline gap-3 px-4 py-3 hover:bg-copper/5 transition-colors"
                  >
                    <span className="app-data text-copper shrink-0">
                      {waiting(a.waitingMs, locale)}
                    </span>
                    <span className="min-w-0">
                      <span className="block text-bone truncate">{a.question}</span>
                      <span className="app-micro text-bone-faint">
                        {a.workflowName} · {a.env}
                      </span>
                    </span>
                  </Link>
                </li>
              ))}
            </ul>
          )}
        </Panel>
      </div>

      {/* ------------------------------------------------------- recent */}
      <section>
        <div className="flex items-baseline justify-between gap-4 pb-3 border-b border-copper-deep mb-1">
          <h2 className="app-label text-bone-faint">{m.overview_recent()}</h2>
          <Link to="/runs" className="app-label text-copper hover:text-copper-bright">
            {m.overview_recent_all()}
          </Link>
        </div>
        {recent.length === 0 ? (
          <Empty title={m.runs_empty()} hint={m.runs_empty_hint()} />
        ) : (
          <RunsTable runs={recent} compact />
        )}
      </section>
    </>
  )
}
