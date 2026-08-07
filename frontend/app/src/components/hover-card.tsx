import { ArrowRight } from 'lucide-react'
import { type ReactNode, useCallback, useState } from 'react'
import { cn } from '#/lib/utils'

/* The card under the pointer.

   Charts used the browser's `title`, which arrives after a delay, renders in
   the operating system's grey, and cannot say "open this". This is the app's
   own: copper rule, ink ground, tabular figures, and a line telling the reader
   what a click gets them.

   The card itself never takes the pointer. It follows the cursor, so anything
   it could catch would be the mark underneath it — the mark is the link, and
   the card only names the destination. */

export interface HoverCardData {
  title: string
  rows: {
    /** Distinct when two rows share a label — a node with two problems. */
    key?: string
    label: string
    value: string
    tone?: 'bad' | 'ok'
    /** Prose rather than a figure: full width, sans, under its label. */
    prose?: boolean
  }[]
  /** Shown when the mark under the pointer is itself a link. */
  linkLabel?: string
}

const OFFSET = 14
/** Rough card size, used to decide which side of the pointer to sit on. */
const WIDTH = 230
const HEIGHT = 130

export function useHoverCard() {
  const [state, setState] = useState<{
    x: number
    y: number
    data: HoverCardData
  } | null>(null)

  const bind = useCallback(
    (data: HoverCardData) => ({
      onMouseEnter: (e: React.MouseEvent) => setState({ x: e.clientX, y: e.clientY, data }),
      onMouseMove: (e: React.MouseEvent) => setState({ x: e.clientX, y: e.clientY, data }),
      onMouseLeave: () => setState(null),
      /* Touch has no hover. The mark's own aria-label carries the same figures,
         so nothing here is the only route to the information. */
      onBlur: () => setState(null),
    }),
    [],
  )

  const card = state ? <HoverCardView {...state} /> : null
  return { card, bind }
}

function HoverCardView({ x, y, data }: { x: number; y: number; data: HoverCardData }) {
  /* Flip near the edges rather than letting the card leave the window. */
  const flipX = typeof window !== 'undefined' && x + OFFSET + WIDTH > window.innerWidth
  const flipY = typeof window !== 'undefined' && y + OFFSET + HEIGHT > window.innerHeight

  return (
    <div
      role="tooltip"
      className={cn(
        'fixed z-50 pointer-events-none w-max max-w-[16rem]',
        'border border-copper bg-ink-deep',
        'animate-stamp',
      )}
      style={{
        left: flipX ? undefined : x + OFFSET,
        right: flipX ? window.innerWidth - x + OFFSET : undefined,
        top: flipY ? undefined : y + OFFSET,
        bottom: flipY ? window.innerHeight - y + OFFSET : undefined,
      }}
    >
      <p className="app-label text-copper px-3 py-2 border-b border-copper-deep">{data.title}</p>

      <dl className="px-3 py-2 grid gap-1.5">
        {data.rows.map((row) =>
          row.prose ? (
            <div
              key={row.key ?? row.label}
              className="border-t border-rule pt-1.5 first:border-t-0 first:pt-0"
            >
              <dt className="app-label text-bone-faint">{row.label}</dt>
              <dd className="app-micro text-bone-dim mt-1 leading-snug">{row.value}</dd>
            </div>
          ) : (
            <div key={row.key ?? row.label} className="flex items-baseline justify-between gap-4">
              <dt className="app-micro text-bone-faint">{row.label}</dt>
              <dd
                className={cn(
                  'app-data',
                  row.tone === 'bad'
                    ? 'text-vermillion'
                    : row.tone === 'ok'
                      ? 'text-verdigris'
                      : 'text-bone',
                )}
              >
                {row.value}
              </dd>
            </div>
          ),
        )}
      </dl>

      {data.linkLabel && (
        <p className="app-micro text-copper px-3 py-2 border-t border-copper-deep flex items-center gap-1.5">
          {data.linkLabel}
          <ArrowRight className="size-3" />
        </p>
      )}
    </div>
  )
}

/** Wraps a chart so the card renders in its stacking context, not the page's. */
export function HoverCardLayer({ children, card }: { children: ReactNode; card: ReactNode }) {
  return (
    <>
      {children}
      {card}
    </>
  )
}
