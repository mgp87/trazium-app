import { createFileRoute } from '@tanstack/react-router'
import { PageHeader, Panel } from '#/components/ui'
import { getLimits } from '#/lib/api/client'
import { count } from '#/lib/format'
import { m } from '#/paraglide/messages'
import { getLocale } from '#/paraglide/runtime'

export const Route = createFileRoute('/limits')({
  loader: async () => ({ limits: await getLimits() }),
  component: Limits,
})

function Limits() {
  const { limits } = Route.useLoaderData()
  const locale = getLocale()

  return (
    <>
      <PageHeader title={m.limits_title()} subtitle={m.limits_subtitle()} />

      <div className="grid md:grid-cols-2 gap-6 mb-8">
        <Panel label={m.limits_concurrency()}>
          <Gauge used={limits.concurrency.used} limit={limits.concurrency.limit} locale={locale} />
        </Panel>
        <Panel label={m.limits_monthly()}>
          <Gauge
            used={limits.runsThisMonth.used}
            limit={limits.runsThisMonth.limit}
            locale={locale}
          />
        </Panel>
      </div>

      <dl className="border-t border-copper-deep">
        <Row
          label={m.limits_retention()}
          value={m.limits_days({ count: String(limits.retentionDays) })}
        />
        <Row
          label={m.limits_maxrun()}
          value={m.limits_minutes({ count: String(limits.maxRunMinutes) })}
        />
        <Row
          label={m.limits_payload()}
          value={m.limits_mb({ count: String(limits.maxStepPayloadMb) })}
        />
        <Row label={m.limits_steps()} value={count(limits.maxSteps, locale)} />
      </dl>
    </>
  )
}

function Gauge({ used, limit, locale }: { used: number; limit: number; locale: string }) {
  const pct = Math.min(100, Math.round((used / limit) * 100))
  const hot = pct >= 80
  return (
    <>
      <p className="app-data text-[1.375rem] leading-none">
        <span className={hot ? 'text-vermillion' : 'text-bone'}>{count(used, locale)}</span>
        <span className="text-bone-faint"> / {count(limit, locale)}</span>
      </p>
      {/* A filled bar between two rules — a gauge, not a progress pill. */}
      <div className="mt-4 h-1.5 bg-rule">
        <div
          className={hot ? 'h-full bg-vermillion' : 'h-full bg-copper'}
          style={{ width: `${pct}%` }}
        />
      </div>
      <p className="app-micro text-bone-faint mt-2">{pct}%</p>
    </>
  )
}

function Row({ label, value }: { label: string; value: string }) {
  return (
    <div className="flex items-baseline justify-between gap-6 border-b border-rule py-4">
      <dt className="app-label text-bone-faint">{label}</dt>
      <dd className="app-data text-bone">{value}</dd>
    </div>
  )
}
