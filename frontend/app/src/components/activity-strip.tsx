import { m } from '#/paraglide/messages'
import { getLocale } from '#/paraglide/runtime'
import { count } from '#/lib/format'

/* Runs per hour as ruled columns — a register read sideways, not a chart
   widget. Failures stack in vermillion on top of the completed count. */
export function ActivityStrip({
  data,
}: {
  data: { hour: number; total: number; failed: number }[]
}) {
  const locale = getLocale()
  const peak = Math.max(1, ...data.map((d) => d.total))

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
          return (
            <div
              key={d.hour}
              className="flex-1 flex flex-col justify-end h-full min-w-0 group"
              title={`${d.total} · ${d.failed}`}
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
            </div>
          )
        })}
      </div>
      <div className="flex justify-between border-t border-rule pt-2 mt-2 gap-4">
        <span className="app-micro text-bone-faint">-24h</span>
        <span className="app-micro text-bone-faint truncate">
          {m.overview_activity_sub()} · {count(peak, locale)}
        </span>
        <span className="app-micro text-bone-faint">now</span>
      </div>
    </figure>
  )
}
