import { Link } from '@tanstack/react-router'
import type { ReactNode } from 'react'
import { cn } from '#/lib/utils'
import { m } from '#/paraglide/messages'
import { type HoverCardData, useHoverCard } from './hover-card'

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
export interface ColumnDatum {
  label: string
  total: number
  bad?: number
  /** Extra lines for the hover card, beyond the total and the failures. */
  rows?: HoverCardData['rows']
  /** Where this bucket's rows live. A column you cannot open is a dead end. */
  to?: string
  params?: Record<string, string>
  search?: Record<string, unknown>
  linkLabel?: string
}

export function Columns({
  data,
  height = 'h-40',
  summary,
  totalLabel,
  badLabel,
}: {
  data: ColumnDatum[]
  height?: string
  summary: string
  totalLabel: string
  badLabel: string
}) {
  const peak = Math.max(1, ...data.map((d) => d.total))
  const { card, bind } = useHoverCard()

  /* The figure beside the bar: a quantity readable only from a mark's length
     is unreadable on touch, where there is no hover to open. Few enough
     buckets carry their own figure and the columns give up the top 12% to
     make room; a dense strip carries the peak on the axis instead. */
  const perColumn = data.length <= 14
  const ceiling = perColumn ? 88 : 100

  return (
    <div>
      <div className={cn('flex items-end gap-px', height)} role="img" aria-label={summary}>
        {data.map((d, i) => {
          const h = (d.total / peak) * ceiling
          const badH = d.total ? ((d.bad ?? 0) / d.total) * h : 0

          const mark = (
            <>
              {perColumn && (
                <span className="app-data block text-center text-[0.625rem] leading-none text-bone-faint pb-1 group-hover:text-copper transition-colors">
                  {d.total}
                </span>
              )}
              {(d.bad ?? 0) > 0 && (
                <div className="w-full bg-vermillion" style={{ height: `${Math.max(badH, 2)}%` }} />
              )}
              <div
                className="w-full bg-copper/40 group-hover:bg-copper transition-colors duration-150"
                style={{ height: `${Math.max(h - badH, d.total ? 2 : 0.5)}%` }}
              />
            </>
          )

          const hover = bind({
            title: d.label,
            rows: [
              { label: totalLabel, value: String(d.total) },
              ...((d.bad ?? 0) > 0
                ? [
                    {
                      label: badLabel,
                      value: String(d.bad),
                      tone: 'bad' as const,
                    },
                  ]
                : []),
              ...(d.rows ?? []),
            ],
            linkLabel: d.to ? d.linkLabel : undefined,
          })

          const shell = 'flex-1 min-w-0 h-full flex flex-col justify-end group'
          /* The label stays on the element for screen readers and for touch,
             where there is no pointer to follow. */
          const aria = `${d.label} · ${totalLabel} ${d.total}${d.bad ? ` · ${badLabel} ${d.bad}` : ''}`

          return d.to ? (
            <Link
              // biome-ignore lint/suspicious/noArrayIndexKey: buckets are positional
              key={i}
              to={d.to}
              params={d.params as never}
              search={d.search as never}
              aria-label={aria}
              className={shell}
              {...hover}
            >
              {mark}
            </Link>
          ) : (
            /* No aria-label here: the wrapper above is `role="img"`, which
               screen readers treat as a leaf, so a label on a plain div inside
               it was never reachable. The bucket's figure is on screen now. */
            // biome-ignore lint/suspicious/noArrayIndexKey: buckets are positional
            <div key={i} className={shell} {...hover}>
              {mark}
            </div>
          )
        })}
      </div>
      <Axis data={data} note={perColumn ? undefined : m.chart_peak({ value: String(peak) })} />
      {card}
    </div>
  )
}

/**
 * A line over the same grid. Used where the quantity is continuous — latency,
 * spend — and a column would imply a count.
 */
export interface LineDatum {
  label: string
  value: number
  /** How the value reads to a person — "$14.20", "1.4 s". */
  display?: string
  rows?: HoverCardData['rows']
  to?: string
  params?: Record<string, string>
  search?: Record<string, unknown>
  linkLabel?: string
}

export function Line({
  data,
  summary,
  valueLabel,
}: {
  data: LineDatum[]
  summary: string
  valueLabel: string
}) {
  const peak = Math.max(1, ...data.map((d) => d.value))
  /* A line has no bars to label, so its two retrievable figures — the highest
     point and where it ended — are stated on the axis. Without them the whole
     panel is a slope nobody can put a number to on a phone. */
  const top = data.reduce((a, b) => (b.value > a.value ? b : a), data[0])
  const last = data[data.length - 1]
  const read = (d?: LineDatum) => d?.display ?? String(d?.value ?? '')
  const step = data.length > 1 ? 100 / (data.length - 1) : 0
  const y = (v: number) => 100 - (v / peak) * 92 - 4
  const points = data.map((d, i) => `${i * step},${y(d.value)}`)
  const { card, bind } = useHoverCard()

  return (
    <div>
      {/* The line is drawn once; the hit zones sit over it as ordinary boxes,
          because a 1.2px stroke is not something anybody can point at. */}
      <div className="relative">
        <svg
          viewBox="0 0 100 100"
          preserveAspectRatio="none"
          className="w-full h-32"
          role="img"
          aria-label={summary}
        >
          {/* Quartile rules, so a slope can be read against something. */}
          {[25, 50, 75].map((p) => (
            <line
              key={p}
              x1="0"
              x2="100"
              y1={p}
              y2={p}
              stroke="var(--color-rule)"
              strokeWidth="0.4"
            />
          ))}
          <polyline
            points={points.join(' ')}
            fill="none"
            stroke="var(--color-copper)"
            strokeWidth="1.2"
            vectorEffect="non-scaling-stroke"
          />
        </svg>

        <div className="absolute inset-0 flex">
          {data.map((d, i) => {
            const hover = bind({
              title: d.label,
              rows: [{ label: valueLabel, value: d.display ?? String(d.value) }, ...(d.rows ?? [])],
              linkLabel: d.to ? d.linkLabel : undefined,
            })
            const aria = `${d.label} · ${valueLabel} ${d.display ?? d.value}`
            const shell =
              'flex-1 min-w-0 relative group before:absolute before:inset-y-0 before:left-1/2 before:w-px before:-translate-x-1/2 before:bg-copper before:opacity-0 hover:before:opacity-40 before:transition-opacity'

            const dot = (
              // biome-ignore lint/correctness/useJsxKeyInIterable: the keyed element is the Link or div below; this is its decoration
              <span
                className="absolute left-1/2 -translate-x-1/2 -translate-y-1/2 size-1.5 bg-copper opacity-0 group-hover:opacity-100 transition-opacity"
                style={{ top: `${y(d.value)}%` }}
                aria-hidden="true"
              />
            )

            return d.to ? (
              <Link
                // biome-ignore lint/suspicious/noArrayIndexKey: buckets are positional
                key={i}
                to={d.to}
                params={d.params as never}
                search={d.search as never}
                aria-label={aria}
                className={shell}
                {...hover}
              >
                {dot}
              </Link>
            ) : (
              /* Same as the columns: the svg above owns `role="img"`, so a
                 label here is unreachable rather than helpful. */
              // biome-ignore lint/suspicious/noArrayIndexKey: buckets are positional
              <div key={i} className={shell} {...hover}>
                {dot}
              </div>
            )
          })}
        </div>
      </div>

      <Axis
        data={data}
        note={`${m.chart_peak({ value: read(top) })} · ${m.chart_last({ value: read(last) })}`}
      />
      {card}
    </div>
  )
}

/** First and last bucket labels, plus the figure the marks alone cannot give. */
function Axis({ data, note }: { data: { label: string }[]; note?: ReactNode }) {
  return (
    <div className="flex items-baseline justify-between border-t border-rule pt-2 mt-2 gap-4">
      <span className="app-micro text-bone-faint">{data[0]?.label}</span>
      {note && <span className="app-data text-[0.6875rem] text-bone-faint truncate">{note}</span>}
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
  rows: {
    key: string
    label: string
    share: number
    value: string
    note?: string
    bad?: boolean
  }[]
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
