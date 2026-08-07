import { Link } from '@tanstack/react-router'
import { count } from '#/lib/format'
import { useSpace } from '#/lib/space'
import { m } from '#/paraglide/messages'
import { getLocale } from '#/paraglide/runtime'
import { useHoverCard } from './hover-card'

/* Runs per hour as ruled columns — a register read sideways, not a chart
   widget. Failures stack in vermillion on top of the completed count. */
export function ActivityStrip({
  data,
}: {
  data: { hour: number; total: number; failed: number }[]
}) {
  const locale = getLocale()
  const space = useSpace()
  const peak = Math.max(1, ...data.map((d) => d.total))
  const { card, bind } = useHoverCard()

  return (
    <figure className="m-0">
      <div
        className="flex items-end gap-[3px] h-28"
        role="img"
        aria-label={m.overview_activity_sub()}
      >
        {data.map((d) => {
          const h = Math.round((d.total / peak) * 100)
          const failedH = d.total ? Math.round((d.failed / d.total) * h) : 0
          /* Hours are counted back from now, so 23 is the current hour. */
          const ago = 23 - d.hour
          const label =
            ago === 0 ? m.activity_this_hour() : m.activity_hours_ago({ n: String(ago) })

          return (
            <Link
              key={d.hour}
              to={space.runs.to}
              params={space.runs.params as never}
              search={{ range: '24h' } as never}
              aria-label={`${label} · ${count(d.total, locale)} · ${count(d.failed, locale)}`}
              className="flex-1 flex flex-col justify-end h-full min-w-0 group"
              {...bind({
                title: label,
                rows: [
                  { label: m.usage_runs(), value: count(d.total, locale) },
                  ...(d.failed > 0
                    ? [
                        {
                          label: m.usage_failed(),
                          value: count(d.failed, locale),
                          tone: 'bad' as const,
                        },
                      ]
                    : []),
                ],
                linkLabel: m.usage_open_runs(),
              })}
            >
              {d.failed > 0 && (
                <div
                  className="w-full bg-vermillion"
                  style={{ height: `${Math.max(failedH, 3)}%` }}
                />
              )}
              <div
                className="w-full bg-copper/45 group-hover:bg-copper transition-colors duration-150"
                style={{ height: `${Math.max(h - failedH, d.total ? 3 : 1)}%` }}
              />
            </Link>
          )
        })}
      </div>
      <div className="flex justify-between border-t border-rule pt-2 mt-2 gap-4">
        <span className="app-micro text-bone-faint">-24h</span>
        {/* The bare number here read as an unexplained "· 2". It is the peak
            bucket, and it is the only figure this strip can be read for
            without a hover, so it says what it is. */}
        <span className="app-micro text-bone-faint truncate">
          {m.overview_activity_sub()} · {m.chart_peak({ value: count(peak, locale) })}
        </span>
        <span className="app-micro text-bone-faint">now</span>
      </div>
      {card}
    </figure>
  )
}
