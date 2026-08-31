import { useNavigate } from '@tanstack/react-router'
import { Download, FileJson, Printer } from 'lucide-react'
import { useState } from 'react'
import { ChartFrame, Columns, Line, Shares } from '#/components/chart'
import { Btn, Metric, PageHeader, Panel, Table, Td, Th } from '#/components/ui'
import { getUsage, type Scope } from '#/lib/api/client'
import type { PlanStanding, UsageRange, UsageReport, UsageSlice } from '#/lib/api/types'
import { downloadCsv, downloadJson, exportName } from '#/lib/export'
import { absolute, count, duration } from '#/lib/format'
import { type Space, useSpace } from '#/lib/space'
import { cn } from '#/lib/utils'
import { m } from '#/paraglide/messages'
import { getLocale } from '#/paraglide/runtime'

const RANGES: UsageRange[] = ['24h', '7d', '30d']

/* One bucket is one day, and the runs list filters on a date range, so the
   link is that day's half-open window — in whichever space the report renders. */
function dayLink(space: Space, startIso: string) {
  const day = startIso.slice(0, 10)
  return {
    ...space.runs,
    search: { range: 'custom' as const, from: day, to: day },
    linkLabel: m.usage_open_runs(),
  }
}

export const validateUsageSearch = (search: Record<string, unknown>): { range: UsageRange } => ({
  range: RANGES.includes(search.range as UsageRange) ? (search.range as UsageRange) : '7d',
})

export function loadUsage(scope: Scope, deps: { range: UsageRange }) {
  return getUsage(deps.range, scope)
}

type Tab = 'executions' | 'tokens' | 'models'

/* Three questions, three tabs, one rollup.

   "How much did we run, and did it work" is an operator's question; "how much
   did the models get asked, and by which workflow" is a capacity question; and
   "which model, how often, how much does it say back" is the one that decides
   whether a workflow ships. They read the same report, so switching tabs never
   refetches and the totals cannot disagree between them.

   None of them is a money question, because nothing in this product knows a
   price. That answer belongs to billing, which will bring a catalogue with an
   effective date — a rate without one silently rewrites a month that already
   closed. */
export function UsageScreen({
  report,
  range,
}: {
  report: Awaited<ReturnType<typeof loadUsage>>
  range: UsageRange
}) {
  /* Route-agnostic: serves both twins, so search updates are typed by hand. */
  const navigate = useNavigate() as unknown as (opts: {
    search: { range: UsageRange }
    replace?: boolean
  }) => Promise<void>
  const locale = getLocale()
  const [tab, setTab] = useState<Tab>('executions')

  const failureRate = report.totals.runs ? report.totals.failed / report.totals.runs : 0

  return (
    <>
      <PageHeader
        title={m.usage_title()}
        subtitle={m.usage_subtitle()}
        actions={
          <>
            <fieldset className="flex border border-rule m-0 p-0 min-w-0">
              <legend className="sr-only">{m.usage_range()}</legend>
              {RANGES.map((r) => (
                <button
                  key={r}
                  type="button"
                  aria-pressed={r === range}
                  onClick={() => navigate({ search: { range: r } })}
                  className={cn(
                    'app-label px-3 py-2 transition-colors duration-150',
                    r === range ? 'text-copper bg-copper/10' : 'text-bone-faint hover:text-bone',
                  )}
                >
                  {m[`usage_range_${r}` as 'usage_range_24h']()}
                </button>
              ))}
            </fieldset>
            <ExportMenu report={report} tab={tab} />
          </>
        }
      />

      {/* The summary line the whole page reconciles to. */}
      <div className="grid grid-cols-2 md:grid-cols-3 xl:grid-cols-6 gap-x-6 gap-y-8 border-y border-rule py-6 mb-8">
        <Metric label={m.usage_runs()} value={count(report.totals.runs, locale)} />
        <Metric
          label={m.usage_failed()}
          value={`${count(report.totals.failed, locale)} · ${(failureRate * 100).toFixed(1)}%`}
          tone={failureRate > 0.05 ? 'bad' : 'default'}
        />
        <Metric label={m.usage_p50()} value={duration(report.totals.p50Ms, locale)} />
        <Metric label={m.usage_p95()} value={duration(report.totals.p95Ms, locale)} />
        <Metric
          label={m.usage_tokens()}
          value={count(report.totals.tokensIn + report.totals.tokensOut, locale)}
          tone="copper"
        />
        <Metric
          label={m.usage_divergences()}
          value={count(report.totals.divergences, locale)}
          tone={report.totals.divergences > 0 ? 'bad' : 'default'}
        />
      </div>

      {/* ------------------------------------------------------ the plan */}
      <PlanBars plan={report.plan} />

      <div className="flex border-b border-rule mb-8 overflow-x-auto" role="tablist">
        {(
          [
            ['executions', m.usage_tab_executions()],
            ['tokens', m.usage_tab_tokens()],
            ['models', m.usage_tab_models()],
          ] as const
        ).map(([key, label]) => (
          <button
            key={key}
            type="button"
            role="tab"
            aria-selected={tab === key}
            onClick={() => setTab(key)}
            className={cn(
              'app-label px-4 py-3 border-b-2 -mb-px transition-colors duration-150',
              tab === key
                ? 'text-copper border-copper'
                : 'text-bone-faint border-transparent hover:text-bone',
            )}
          >
            {label}
          </button>
        ))}
      </div>

      {tab === 'executions' && <Executions report={report} />}
      {tab === 'tokens' && <Tokens report={report} />}
      {tab === 'models' && <Models report={report} />}
    </>
  )
}

/* ------------------------------------------------------------- executions */

function Executions({ report }: { report: UsageReport }) {
  const space = useSpace()
  const locale = getLocale()
  const labels = bucketLabels(report, locale)

  return (
    <div className="grid gap-6">
      <ChartFrame
        title={m.usage_chart_runs()}
        meta={m.usage_chart_runs_meta({
          grain: report.grain === 'hour' ? m.usage_hourly() : m.usage_daily(),
        })}
      >
        <Columns
          data={report.buckets.map((b, i) => ({
            label: labels[i],
            total: b.runs,
            bad: b.failed,
            rows: [
              { label: m.usage_p95(), value: duration(b.p95Ms, locale) },
              { label: m.usage_tokens(), value: count(b.tokens, locale) },
            ],
            /* Straight to the runs that made the column, over exactly this
               bucket's day — not "around then". */
            ...dayLink(space, b.start),
          }))}
          summary={m.usage_chart_runs()}
          totalLabel={m.usage_runs()}
          badLabel={m.usage_failed()}
        />
      </ChartFrame>

      <div className="grid gap-6 lg:grid-cols-2">
        <ChartFrame title={m.usage_chart_latency()} meta={m.usage_p95()}>
          <Line
            data={report.buckets.map((b, i) => ({
              label: labels[i],
              value: b.p95Ms,
              display: duration(b.p95Ms, locale),
              rows: [
                { label: m.usage_p50(), value: duration(b.p50Ms, locale) },
                { label: m.usage_runs(), value: count(b.runs, locale) },
              ],
              ...dayLink(space, b.start),
            }))}
            summary={m.usage_chart_latency()}
            valueLabel={m.usage_p95()}
          />
        </ChartFrame>

        <ChartFrame title={m.usage_chart_approvals()} meta={m.usage_chart_approvals_meta()}>
          <Columns
            data={report.buckets.map((b, i) => ({
              label: labels[i],
              total: b.approvals,
              ...dayLink(space, b.start),
            }))}
            summary={m.usage_chart_approvals()}
            totalLabel={m.usage_chart_approvals()}
            badLabel={m.usage_failed()}
          />
        </ChartFrame>
      </div>

      <div className="grid gap-6 lg:grid-cols-2">
        <Panel label={m.usage_by_workflow()}>
          <SliceTable slices={report.byWorkflow} />
        </Panel>
        <Panel label={m.usage_by_environment()}>
          <SliceTable slices={report.byEnvironment} />
        </Panel>
      </div>
    </div>
  )
}

function SliceTable({ slices }: { slices: UsageSlice[] }) {
  const locale = getLocale()
  return (
    <Shares
      rows={slices.map((s) => ({
        key: s.key,
        label: s.label,
        share: s.share,
        value: count(s.runs, locale),
        bad: s.runs > 0 && s.failed / s.runs > 0.05,
        note: `${count(s.failed, locale)} ${m.usage_failed().toLowerCase()} · p95 ${duration(s.p95Ms, locale)}`,
      }))}
    />
  )
}

/* ------------------------------------------------------------------- plan */

/* Where this month stands, before anything else on the page.

   A bar rather than a number because the question is "how much is left", and
   a person reads that from a length faster than from arithmetic. It turns
   copper past 80% and vermillion past 95% — the same two thresholds that put
   an event in the organisation's chain, so the screen and the record agree
   about when somebody should have been told. */

function PlanBars({ plan }: { plan: PlanStanding }) {
  const locale = getLocale()
  const metered = plan.runsAllowed > 0
  const fraction = metered ? Math.min(1, plan.runsUsed / plan.runsAllowed) : 0
  const tone = fraction >= 0.95 ? 'bg-vermillion' : fraction >= 0.8 ? 'bg-copper' : 'bg-verdigris'

  return (
    <section className="border border-rule bg-ink-deep p-4 mb-8">
      <div className="flex flex-wrap items-baseline gap-x-4 gap-y-1">
        <p className="app-label text-bone-faint">{m.usage_plan()}</p>
        <p className="app-data text-bone">
          {metered
            ? m.usage_plan_runs({
                used: count(plan.runsUsed, locale),
                allowed: count(plan.runsAllowed, locale),
              })
            : m.usage_plan_unmetered()}
        </p>
        <p className="app-micro text-bone-faint ml-auto">
          {m.usage_plan_resets({ when: absolute(plan.resetsAt, locale) })}
        </p>
      </div>

      {metered && (
        // biome-ignore lint/a11y/useSemanticElements: <meter> cannot be given a fill this design can style consistently across browsers; the ARIA role carries the same information
        <div
          className="h-1.5 bg-rule mt-3"
          role="meter"
          aria-valuenow={plan.runsUsed}
          aria-valuemin={0}
          aria-valuemax={plan.runsAllowed}
          aria-label={m.usage_plan()}
        >
          <div
            className={cn('h-full transition-[width]', tone)}
            style={{ width: `${fraction * 100}%` }}
          />
        </div>
      )}

      <dl className="grid grid-cols-2 md:grid-cols-3 gap-x-6 gap-y-4 mt-4">
        <Metric label={m.usage_concurrency()} value={count(plan.concurrency, locale)} />
        <Metric
          label={m.usage_retention()}
          value={m.usage_retention_days({ days: String(plan.retentionDays) })}
        />
        {/* What is actually held, beside what is promised: a ninety-day
            window over three days of history is a number that needs the
            other number next to it. */}
        <Metric
          label={m.usage_history_from()}
          value={plan.oldestRun ? absolute(plan.oldestRun, locale) : '—'}
        />
      </dl>
    </section>
  )
}

/* ----------------------------------------------------------------- tokens */

/* What was spent, in the only unit this product can account for.

   Money is deliberately absent. Nothing here knows what a model costs: there
   is no price catalogue, and there will not be one until billing brings one
   with an effective date, because a price without one silently rewrites last
   month's figures. Tokens are counted from the events that reported them, so
   every number on this tab can be taken back to a row. */

function Tokens({ report }: { report: UsageReport }) {
  const space = useSpace()
  const locale = getLocale()
  const labels = bucketLabels(report, locale)
  const total = report.totals.tokensIn + report.totals.tokensOut

  return (
    <div className="grid gap-6">
      <ChartFrame title={m.usage_chart_tokens()} meta={m.usage_chart_tokens_meta()}>
        <Line
          data={report.buckets.map((b, i) => ({
            label: labels[i],
            value: b.tokens,
            display: count(b.tokens, locale),
            rows: [
              { label: m.usage_runs(), value: count(b.runs, locale) },
              { label: m.usage_p95(), value: duration(b.p95Ms, locale) },
            ],
            ...dayLink(space, b.start),
          }))}
          summary={m.usage_chart_tokens()}
          valueLabel={m.usage_tokens()}
        />
      </ChartFrame>

      <Panel label={m.usage_tokens()} meta={m.usage_no_pricing_meta()}>
        <div className="grid grid-cols-2 md:grid-cols-4 gap-x-6 gap-y-8">
          <Metric label={m.usage_tokens_in()} value={count(report.totals.tokensIn, locale)} />
          <Metric label={m.usage_tokens_out()} value={count(report.totals.tokensOut, locale)} />
          <Metric
            label={m.usage_per_run()}
            value={count(report.totals.runs ? Math.round(total / report.totals.runs) : 0, locale)}
          />
          <Metric label={m.usage_approvals()} value={count(report.totals.approvals, locale)} />
        </div>
        <p className="app-micro text-bone-faint mt-6 max-w-[70ch]">{m.usage_no_pricing_note()}</p>
      </Panel>

      <div className="grid gap-6 lg:grid-cols-2">
        <Panel label={m.usage_tokens_by_workflow()}>
          <Shares
            rows={report.byWorkflow.map((s) => ({
              key: s.key,
              label: s.label,
              share: total ? s.tokens / total : 0,
              value: count(s.tokens, locale),
              note: `${count(s.runs, locale)} ${m.usage_runs().toLowerCase()}`,
            }))}
          />
        </Panel>
        <Panel label={m.usage_runs_by_trigger()}>
          <Shares
            rows={report.byTrigger.map((s) => ({
              key: s.key,
              label: s.label,
              share: s.share,
              value: count(s.runs, locale),
              note: `${count(s.failed, locale)} ${m.usage_failed().toLowerCase()}`,
            }))}
          />
        </Panel>
      </div>
    </div>
  )
}

/* ----------------------------------------------------------------- models */

function Models({ report }: { report: UsageReport }) {
  const locale = getLocale()
  const totalCalls = report.models.reduce((a, x) => a + x.calls, 0)

  return (
    <div className="grid gap-6">
      <div className="grid grid-cols-2 md:grid-cols-4 gap-x-6 gap-y-8 border-b border-rule pb-6">
        <Metric label={m.usage_calls()} value={count(totalCalls, locale)} tone="copper" />
        <Metric label={m.usage_tokens_in()} value={count(report.totals.tokensIn, locale)} />
        <Metric label={m.usage_tokens_out()} value={count(report.totals.tokensOut, locale)} />
        <Metric label={m.usage_models_used()} value={count(report.models.length, locale)} />
      </div>

      <Table>
        <thead>
          <tr>
            <Th>{m.usage_model()}</Th>
            <Th>{m.usage_provider()}</Th>
            <Th className="text-right">{m.usage_calls()}</Th>
            <Th className="text-right">{m.usage_tokens_in()}</Th>
            <Th className="text-right">{m.usage_tokens_out()}</Th>
            <Th className="text-right">{m.usage_avg_out()}</Th>
          </tr>
        </thead>
        <tbody>
          {report.models.map((mo) => (
            <tr key={`${mo.provider}:${mo.model}`}>
              <Td>
                <span className="app-data text-bone">{mo.model}</span>
              </Td>
              <Td>
                <span className="text-bone-faint">{mo.provider}</span>
              </Td>
              <Td className="text-right">{count(mo.calls, locale)}</Td>
              <Td className="text-right">{count(mo.tokensIn, locale)}</Td>
              <Td className="text-right">{count(mo.tokensOut, locale)}</Td>
              <Td className="text-right">{count(mo.avgOutPerCall, locale)}</Td>
            </tr>
          ))}
        </tbody>
      </Table>

      {/* Every figure above is counted from the `llm.called` events, one per
          call, which is why a model that ran once appears once. */}
      <p className="app-micro text-bone-faint max-w-[76ch]">{m.usage_models_note()}</p>

      <Panel label={m.usage_model_share()}>
        <Shares
          rows={report.models.map((mo) => ({
            key: `${mo.provider}:${mo.model}`,
            label: mo.model,
            share: totalCalls ? mo.calls / totalCalls : 0,
            value: count(mo.calls, locale),
            note: m.usage_model_note({ avg: count(mo.avgOutPerCall, locale) }),
          }))}
        />
      </Panel>
    </div>
  )
}

/* ----------------------------------------------------------------- export */

function ExportMenu({ report, tab }: { report: UsageReport; tab: Tab }) {
  const name = (ext: string) => exportName(tab, report.range, report.to, ext)

  const csv = () => {
    if (tab === 'models') {
      downloadCsv(
        name('csv'),
        [
          { key: 'model', get: (r: UsageReport['models'][number]) => r.model },
          { key: 'provider', get: (r) => r.provider },
          { key: 'calls', get: (r) => r.calls },
          { key: 'tokens_in', get: (r) => r.tokensIn },
          { key: 'tokens_out', get: (r) => r.tokensOut },
          { key: 'avg_out_per_call', get: (r) => r.avgOutPerCall },
        ],
        report.models,
      )
      return
    }
    downloadCsv(
      name('csv'),
      [
        {
          key: 'bucket_start',
          get: (b: UsageReport['buckets'][number]) => b.start,
        },
        { key: 'runs', get: (b) => b.runs },
        { key: 'failed', get: (b) => b.failed },
        { key: 'approvals', get: (b) => b.approvals },
        { key: 'p50_ms', get: (b) => b.p50Ms },
        { key: 'p95_ms', get: (b) => b.p95Ms },
        { key: 'tokens', get: (b) => b.tokens },
      ],
      report.buckets,
    )
  }

  return (
    <>
      <Btn size="sm" variant="ghost" onClick={csv}>
        <Download className="size-3.5" />
        {m.usage_export_csv()}
      </Btn>
      <Btn size="sm" variant="ghost" onClick={() => downloadJson(name('json'), report)}>
        <FileJson className="size-3.5" />
        {m.usage_export_json()}
      </Btn>
      {/* Print is the PDF path: the stylesheet already lays the page out for
          paper, so there is no second renderer to keep in step. */}
      <Btn size="sm" variant="ghost" onClick={() => window.print()}>
        <Printer className="size-3.5" />
        {m.usage_print()}
      </Btn>
    </>
  )
}

/** Bucket labels: hour of day for 24h, day and month otherwise. */
function bucketLabels(report: UsageReport, locale: string): string[] {
  const fmt = new Intl.DateTimeFormat(
    locale,
    report.grain === 'hour'
      ? { hour: '2-digit', minute: '2-digit' }
      : { day: 'numeric', month: 'short' },
  )
  return report.buckets.map((b) => fmt.format(new Date(b.start)))
}
