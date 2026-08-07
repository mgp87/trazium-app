import { useNavigate } from '@tanstack/react-router'
import { Download, FileJson, Printer } from 'lucide-react'
import { useState } from 'react'
import { ChartFrame, Columns, Line, Shares } from '#/components/chart'
import { Btn, Metric, PageHeader, Panel, Table, Td, Th } from '#/components/ui'
import { getUsage, type Scope } from '#/lib/api/client'
import type { UsageRange, UsageReport, UsageSlice } from '#/lib/api/types'
import { downloadCsv, downloadJson, exportName } from '#/lib/export'
import { count, duration, money } from '#/lib/format'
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

type Tab = 'executions' | 'spend' | 'models'

/* Three questions, three tabs, one rollup.

   "How much did we run, and did it work" is an operator's question; "what is
   this costing and where is it going" is a budget holder's; "which model, at
   what rate, and what would it be without caching" is the one that decides
   whether a workflow ships. They read the same report, so switching tabs never
   refetches and the totals cannot disagree between them. */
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
          label={m.usage_spend()}
          value={money(report.totals.costUsd, locale)}
          tone="copper"
        />
        <Metric
          label={m.usage_divergences()}
          value={count(report.totals.divergences, locale)}
          tone={report.totals.divergences > 0 ? 'bad' : 'default'}
        />
      </div>

      <div className="flex border-b border-rule mb-8 overflow-x-auto" role="tablist">
        {(
          [
            ['executions', m.usage_tab_executions()],
            ['spend', m.usage_tab_spend()],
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
      {tab === 'spend' && <Spend report={report} />}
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
              { label: m.usage_cost(), value: money(b.costUsd, locale) },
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
        note: `${count(s.failed, locale)} ${m.usage_failed().toLowerCase()} · p95 ${duration(s.p95Ms, locale)} · ${money(s.costUsd, locale)}`,
      }))}
    />
  )
}

/* ------------------------------------------------------------------ spend */

function Spend({ report }: { report: UsageReport }) {
  const space = useSpace()
  const locale = getLocale()
  const labels = bucketLabels(report, locale)

  return (
    <div className="grid gap-6">
      <ChartFrame title={m.usage_chart_spend()} meta={m.usage_chart_spend_meta()}>
        <Line
          data={report.buckets.map((b, i) => ({
            label: labels[i],
            value: b.costUsd,
            display: money(b.costUsd, locale),
            rows: [
              { label: m.usage_runs(), value: count(b.runs, locale) },
              {
                label: m.usage_tokens(),
                value: count(b.tokensIn + b.tokensOut, locale),
              },
            ],
            ...dayLink(space, b.start),
          }))}
          summary={m.usage_chart_spend()}
          valueLabel={m.usage_cost()}
        />
      </ChartFrame>

      <Panel
        label={m.usage_projection()}
        meta={m.usage_projection_meta({
          days: String(report.projection.basisDays),
        })}
      >
        <div className="grid grid-cols-2 md:grid-cols-4 gap-x-6 gap-y-8">
          <Metric label={m.usage_mtd()} value={money(report.projection.monthToDateUsd, locale)} />
          <Metric
            label={m.usage_month_end()}
            value={money(report.projection.costUsd, locale)}
            tone="copper"
          />
          <Metric label={m.usage_projected_runs()} value={count(report.projection.runs, locale)} />
          <Metric
            label={m.usage_per_run()}
            value={money(
              report.totals.runs ? report.totals.costUsd / report.totals.runs : 0,
              locale,
            )}
          />
        </div>
        <p className="app-micro text-bone-faint mt-6 max-w-[70ch]">{m.usage_projection_note()}</p>
      </Panel>

      <div className="grid gap-6 lg:grid-cols-2">
        <Panel label={m.usage_cost_by_workflow()}>
          <Shares
            rows={report.byWorkflow.map((s) => ({
              key: s.key,
              label: s.label,
              share: s.share,
              value: money(s.costUsd, locale),
              note: `${count(s.runs, locale)} ${m.usage_runs().toLowerCase()} · ${money(s.runs ? s.costUsd / s.runs : 0, locale)}/${m.usage_run_singular()}`,
            }))}
          />
        </Panel>
        <Panel label={m.usage_cost_by_trigger()}>
          <Shares
            rows={report.byTrigger.map((s) => ({
              key: s.key,
              label: s.label,
              share: s.share,
              value: money(s.costUsd, locale),
              note: `${count(s.runs, locale)} ${m.usage_runs().toLowerCase()}`,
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
  const totalModelCost = report.models.reduce((a, x) => a + x.costUsd, 0)
  const saved = report.models.reduce((a, x) => a + (x.uncachedCostUsd - x.costUsd), 0)
  const tokens = (n: number) => `${count(Math.round(n / 1000), locale)}k`

  return (
    <div className="grid gap-6">
      <div className="grid grid-cols-2 md:grid-cols-4 gap-x-6 gap-y-8 border-b border-rule pb-6">
        <Metric label={m.usage_model_spend()} value={money(totalModelCost, locale)} tone="copper" />
        <Metric label={m.usage_tokens_in()} value={tokens(report.totals.tokensIn)} />
        <Metric label={m.usage_tokens_out()} value={tokens(report.totals.tokensOut)} />
        <Metric label={m.usage_cache_saving()} value={money(saved, locale)} tone="ok" />
      </div>

      {/* The rates are shown beside the totals on purpose: an estimate whose
          arithmetic is hidden is a number you have to trust rather than check. */}
      <Table>
        <thead>
          <tr>
            <Th>{m.usage_model()}</Th>
            <Th>{m.usage_provider()}</Th>
            <Th className="text-right">{m.usage_calls()}</Th>
            <Th className="text-right">{m.usage_tokens_in()}</Th>
            <Th className="text-right">{m.usage_tokens_out()}</Th>
            <Th className="text-right">{m.usage_rate()}</Th>
            <Th className="text-right">{m.usage_cost()}</Th>
          </tr>
        </thead>
        <tbody>
          {report.models.map((mo) => (
            <tr key={mo.model}>
              <Td>
                <span className="app-data text-bone">{mo.model}</span>
              </Td>
              <Td>
                <span className="text-bone-faint">{mo.provider}</span>
              </Td>
              <Td className="text-right">{count(mo.calls, locale)}</Td>
              <Td className="text-right">
                {tokens(mo.tokensIn)}
                <span className="text-bone-faint">
                  {' '}
                  · {tokens(mo.cachedTokensIn)} {m.usage_cached()}
                </span>
              </Td>
              <Td className="text-right">{tokens(mo.tokensOut)}</Td>
              <Td className="text-right">
                <span className="app-data text-bone-faint">
                  {mo.priceIn} / {mo.priceOut}
                </span>
              </Td>
              <Td className="text-right">
                <span className="app-data text-copper">{money(mo.costUsd, locale)}</span>
              </Td>
            </tr>
          ))}
        </tbody>
      </Table>

      <p className="app-micro text-bone-faint max-w-[76ch]">{m.usage_rate_note()}</p>

      <Panel label={m.usage_model_share()}>
        <Shares
          rows={report.models.map((mo) => ({
            key: mo.model,
            label: mo.model,
            share: totalModelCost ? mo.costUsd / totalModelCost : 0,
            value: money(mo.costUsd, locale),
            note: m.usage_model_note({
              avg: count(mo.avgOutPerCall, locale),
              without: money(mo.uncachedCostUsd, locale),
            }),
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
          { key: 'cached_tokens_in', get: (r) => r.cachedTokensIn },
          { key: 'tokens_out', get: (r) => r.tokensOut },
          { key: 'usd_per_mtok_in', get: (r) => r.priceIn },
          { key: 'usd_per_mtok_out', get: (r) => r.priceOut },
          { key: 'cost_usd', get: (r) => r.costUsd },
          { key: 'cost_usd_without_cache', get: (r) => r.uncachedCostUsd },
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
        { key: 'cost_usd', get: (b) => b.costUsd },
        { key: 'tokens_in', get: (b) => b.tokensIn },
        { key: 'tokens_out', get: (b) => b.tokensOut },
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
