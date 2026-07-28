import type { ReactNode } from 'react'
import { cn } from '#/lib/utils'

/* Charts as ruled registers.

   No chart library: every mark here is a div or an SVG path on the same grid
   as the tables beside it, which keeps zero radius, zero shadow and the two
   patinas without fighting a vendor's defaults. The rule is that a chart shows
   shape and the figure beside it carries the value — nobody should have to
   read a quantity off a bar.

   Everything takes `label`ed data and renders an accessible `img` role with a
   summary, because on touch there is no hover to reveal a tooltip. */

export function ChartFrame({
  title,
  meta,
  children,
  actions,
}: {
  title: string
  meta?: string
  actions?: ReactNode
  children: ReactNode
}) {
  return (
    <figure className="m-0 border border-rule bg-ink-raised">
      <figcaption className="flex flex-wrap items-baseline gap-x-4 gap-y-1 border-b border-rule px-4 py-3">
        <span className="app-label text-bone">{title}</span>
        {meta && <span className="app-micro text-bone-faint">{meta}</span>}
        {actions && <span className="ml-auto flex items-center gap-2">{actions}</span>}
      </figcaption>
      <div className="p-4">{children}</div>
    </figure>
  )
}

/**
 * Stacked columns: the total in copper with the failed portion in vermillion
 * on top, one column per bucket. The same idiom as the overview strip, sized
 * for a full-width panel.
 */
export function Columns({
  data,
  height = 'h-40',
  summary,
}: {
  data: { label: string; total: number; bad?: number }[]
  height?: string
  summary: string
}) {
  const peak = Math.max(1, ...data.map((d) => d.total))

  return (
    <div>
      <div className={cn('flex items-end gap-px', height)} role="img" aria-label={summary}>
        {data.map((d, i) => {
          const h = (d.total / peak) * 100
          const badH = d.total ? ((d.bad ?? 0) / d.total) * h : 0
          return (
            <div
              key={i}
              className="flex-1 min-w-0 h-full flex flex-col justify-end group"
              title={`${d.label} · ${d.total}${d.bad ? ` · ${d.bad}` : ''}`}
            >
              {(d.bad ?? 0) > 0 && (
                <div className="w-full bg-vermillion" style={{ height: `${Math.max(badH, 2)}%` }} />
              )}
              <div
                className="w-full bg-copper/40 group-hover:bg-copper transition-colors duration-150"
                style={{ height: `${Math.max(h - badH, d.total ? 2 : 0.5)}%` }}
              />
            </div>
          )
        })}
      </div>
      <Axis data={data} />
    </div>
  )
}

/**
 * A line over the same grid. Used where the quantity is continuous — latency,
 * spend — and a column would imply a count.
 */
export function Line({
  data,
  summary,
  tone = 'copper',
}: {
  data: { label: string; value: number }[]
  summary: string
  tone?: 'copper' | 'verdigris'
}) {
  const peak = Math.max(1, ...data.map((d) => d.value))
  const step = data.length > 1 ? 100 / (data.length - 1) : 0
  const y = (v: number) => 100 - (v / peak) * 92 - 4
  const points = data.map((d, i) => `${i * step},${y(d.value)}`)
  const stroke = tone === 'copper' ? 'var(--color-copper)' : 'var(--color-verdigris)'

  return (
    <div>
      <svg
        viewBox="0 0 100 100"
        preserveAspectRatio="none"
        className="w-full h-32"
        role="img"
        aria-label={summary}
      >
        {/* Quartile rules, so a slope can be read against something. */}
        {[25, 50, 75].map((p) => (
          <line key={p} x1="0" x2="100" y1={p} y2={p} stroke="var(--color-rule)" strokeWidth="0.4" />
        ))}
        <polyline
          points={points.join(' ')}
          fill="none"
          stroke={stroke}
          strokeWidth="1.2"
          vectorEffect="non-scaling-stroke"
        />
      </svg>
      <Axis data={data} />
    </div>
  )
}

/** First and last bucket labels. Everything between is legible from the tooltip. */
function Axis({ data }: { data: { label: string }[] }) {
  return (
    <div className="flex justify-between border-t border-rule pt-2 mt-2 gap-4">
      <span className="app-micro text-bone-faint">{data[0]?.label}</span>
      <span className="app-micro text-bone-faint">{data[data.length - 1]?.label}</span>
    </div>
  )
}

/**
 * A share register: one row per slice, the bar sized by share and the figures
 * in tabular mono beside it. Reads at three rows and at thirty.
 */
export function Shares({
  rows,
}: {
  rows: { key: string; label: string; share: number; value: string; note?: string; bad?: boolean }[]
}) {
  return (
    <ol>
      {rows.map((row) => (
        <li key={row.key} className="border-b border-rule last:border-b-0 py-2.5 first:pt-0">
          <div className="flex items-baseline gap-4">
            <span className="text-bone truncate min-w-0 flex-1">{row.label}</span>
            <span className={cn('app-data', row.bad ? 'text-vermillion' : 'text-bone')}>
              {row.value}
            </span>
            <span className="app-data text-bone-faint w-12 text-right">
              {Math.round(row.share * 100)}%
            </span>
          </div>
          <div className="h-1 bg-ink mt-2" aria-hidden="true">
            <div
              className={cn('h-full', row.bad ? 'bg-vermillion' : 'bg-copper')}
              style={{ width: `${Math.max(row.share * 100, 0.6)}%` }}
            />
          </div>
          {row.note && <p className="app-micro text-bone-faint mt-1.5">{row.note}</p>}
        </li>
      ))}
    </ol>
  )
}
