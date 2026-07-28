/* The system's primitives, in the ledger vocabulary: rules and tone-steps,
   never cards or shadows. See /DESIGN.md at the repo root. */

import {
  useEffect,
  useId,
  useRef,
  useState,
  type ReactNode,
  type SelectHTMLAttributes,
  type InputHTMLAttributes,
} from 'react'
import { Check, Copy, HelpCircle, X } from 'lucide-react'
import { useHoverCard } from './hover-card'
import { Link } from '@tanstack/react-router'
import { cn } from '#/lib/utils'
import type { RunState } from '#/lib/api/types'
import { m } from '#/paraglide/messages'

/* --------------------------------------------------------------- buttons */

type BtnProps = {
  variant?: 'primary' | 'ghost' | 'danger' | 'quiet'
  size?: 'sm' | 'md'
  children: ReactNode
} & React.ButtonHTMLAttributes<HTMLButtonElement>

export function Btn({ variant = 'ghost', size = 'md', className, children, ...rest }: BtnProps) {
  return (
    <button
      type="button"
      className={cn(
        'app-label inline-flex items-center gap-2 border transition-colors duration-150',
        'disabled:opacity-40 disabled:pointer-events-none',
        size === 'sm' ? 'px-3 py-1.5' : 'px-4 py-2.5',
        variant === 'primary' &&
          'bg-copper text-ink-deep border-copper font-semibold hover:bg-copper-bright hover:border-copper-bright',
        variant === 'ghost' &&
          'bg-transparent text-bone border-rule hover:text-copper hover:border-copper',
        variant === 'danger' &&
          'bg-transparent text-vermillion border-vermillion/60 hover:border-vermillion hover:bg-vermillion/10',
        variant === 'quiet' &&
          'bg-transparent text-bone-dim border-transparent hover:text-copper',
        className,
      )}
      {...rest}
    >
      {children}
    </button>
  )
}

/* --------------------------------------------------------------- tooltip */

/* A note that appears on hover and on focus, wired by id so a screen reader
   reads it with the thing it explains. CSS does the showing; there is no
   floating-element library here and nothing to position at runtime, because
   every use sits in normal flow with room above it. */
export function Tip({
  text,
  children,
  className,
}: {
  text: string
  children: ReactNode
  className?: string
}) {
  const id = `${useId()}-tip`
  return (
    <span className={cn('group/tip relative inline-flex items-center', className)}>
      {/* A button, not a focusable span: the trigger has to be reachable by
          keyboard for the tooltip to be readable without a mouse, and a bare
          tabindex on a span announces nothing. */}
      <button type="button" aria-describedby={id} className="inline-flex items-center text-left">
        {children}
      </button>
      <span
        id={id}
        role="tooltip"
        className={cn(
          'pointer-events-none absolute bottom-full left-0 mb-2 z-30 w-max max-w-[34ch]',
          'border border-copper-deep bg-ink-deep px-3 py-2 text-bone-dim app-micro normal-case tracking-normal leading-snug',
          'opacity-0 translate-y-1 transition-[opacity,transform] duration-150',
          'group-hover/tip:opacity-100 group-hover/tip:translate-y-0',
          'group-focus-within/tip:opacity-100 group-focus-within/tip:translate-y-0',
        )}
      >
        {text}
      </span>
    </span>
  )
}

/** The `?` affordance next to a label. Same tooltip, standard target. */
export function Explain({ text, className }: { text: string; className?: string }) {
  return (
    <Tip text={text} className={className}>
      <HelpCircle
        className="size-3.5 text-bone-faint hover:text-copper transition-colors"
        aria-label={text}
      />
    </Tip>
  )
}

/* ----------------------------------------------------------------- modal */

/* One dialog for every create/edit flow in the app. Escape closes, focus moves
   in on open and back out on close, and the backdrop is a click target. */
export function Modal({
  open,
  onClose,
  title,
  description,
  children,
  footer,
  wide = false,
}: {
  open: boolean
  onClose: () => void
  title: string
  description?: string
  children: ReactNode
  footer?: ReactNode
  wide?: boolean
}) {
  const panel = useRef<HTMLDivElement>(null)
  const restoreTo = useRef<HTMLElement | null>(null)

  useEffect(() => {
    if (!open) return
    restoreTo.current = document.activeElement as HTMLElement | null
    panel.current?.querySelector<HTMLElement>('input, select, textarea, button')?.focus()

    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') return onClose()
      if (e.key !== 'Tab') return
      const focusable = panel.current?.querySelectorAll<HTMLElement>(
        'input:not([disabled]), button:not([disabled]), select, textarea, [href]',
      )
      if (!focusable?.length) return
      const first = focusable[0]
      const last = focusable[focusable.length - 1]
      if (e.shiftKey && document.activeElement === first) {
        e.preventDefault()
        last.focus()
      } else if (!e.shiftKey && document.activeElement === last) {
        e.preventDefault()
        first.focus()
      }
    }
    document.addEventListener('keydown', onKey)
    return () => {
      document.removeEventListener('keydown', onKey)
      restoreTo.current?.focus()
    }
  }, [open, onClose])

  if (!open) return null

  return (
    <div className="fixed inset-0 z-50 flex items-start justify-center overflow-y-auto px-4 py-[6vh]">
      {/* The backdrop is a click target, not a control: Escape already closes
          the dialog, so there is nothing here a keyboard user cannot reach. */}
      <button
        type="button"
        tabIndex={-1}
        aria-hidden="true"
        onClick={onClose}
        className="fixed inset-0 bg-ink-deep/80 cursor-default"
      />
      <div
        ref={panel}
        role="dialog"
        aria-modal="true"
        aria-label={title}
        className={cn(
          'relative',
          'w-full bg-ink-raised border border-copper-deep',
          wide ? 'max-w-3xl' : 'max-w-lg',
        )}
      >
        <header className="flex items-start justify-between gap-4 px-5 py-4 border-b border-rule">
          <span className="min-w-0">
            <h2 className="app-title text-bone text-[1.0625rem]">{title}</h2>
            {description && (
              <p className="app-micro text-bone-faint mt-1.5 max-w-[56ch]">{description}</p>
            )}
          </span>
          <button
            type="button"
            onClick={onClose}
            aria-label={m.common_close()}
            className="text-bone-faint hover:text-copper transition-colors shrink-0"
          >
            <X className="size-4" />
          </button>
        </header>

        <div className="px-5 py-5 grid gap-5">{children}</div>

        {footer && (
          <footer className="flex flex-wrap justify-end gap-2 px-5 py-4 border-t border-rule">
            {footer}
          </footer>
        )}
      </div>
    </div>
  )
}

/* ---------------------------------------------------------------- stamps */

export function Stamp({
  tone,
  children,
  className,
}: {
  tone: 'ok' | 'bad' | 'wait' | 'neutral'
  children: ReactNode
  className?: string
}) {
  return (
    <span
      className={cn(
        'app-label inline-flex items-center gap-1.5 border px-2 py-1 whitespace-nowrap',
        tone === 'ok' && 'text-verdigris border-verdigris/50',
        tone === 'bad' && 'text-vermillion border-vermillion bg-vermillion/8',
        tone === 'wait' && 'text-copper border-copper/50',
        tone === 'neutral' && 'text-bone-faint border-rule',
        className,
      )}
    >
      {children}
    </span>
  )
}

const STATE_TONE: Record<RunState, 'ok' | 'bad' | 'wait' | 'neutral'> = {
  completed: 'ok',
  failed: 'bad',
  cancelled: 'neutral',
  running: 'wait',
  pending: 'neutral',
  waiting_approval: 'wait',
}

const STATE_LABEL: Record<RunState, () => string> = {
  completed: m.state_completed,
  failed: m.state_failed,
  cancelled: m.state_cancelled,
  running: m.state_running,
  pending: m.state_pending,
  waiting_approval: m.state_waiting_approval,
}

export function StateStamp({ state }: { state: RunState }) {
  return (
    <Stamp tone={STATE_TONE[state]}>
      {state === 'running' && (
        <span className="size-1.5 bg-copper animate-pulse" aria-hidden="true" />
      )}
      {STATE_LABEL[state]()}
    </Stamp>
  )
}

/* ----------------------------------------------------------------- hash */

export function Hash({
  value,
  tone = 'default',
  copyable = true,
  className,
}: {
  value: string
  tone?: 'default' | 'copper' | 'bad'
  copyable?: boolean
  className?: string
}) {
  const [copied, setCopied] = useState(false)

  if (!copyable) {
    return <span className={cn('app-data', toneClass(tone), className)}>{value}</span>
  }

  return (
    <button
      type="button"
      title={m.common_copy()}
      aria-label={`${m.common_copy()} ${value}`}
      onClick={() => {
        void navigator.clipboard?.writeText(value)
        setCopied(true)
        setTimeout(() => setCopied(false), 1400)
      }}
      className={cn(
        'app-data group inline-target inline-flex items-center gap-1.5 hover:text-copper transition-colors',
        toneClass(tone),
        className,
      )}
    >
      {value}
      {copied ? (
        <Check className="size-3 text-copper" />
      ) : (
        <Copy className="size-3 opacity-40 [@media(hover:hover)]:opacity-0 [@media(hover:hover)]:group-hover:opacity-60 transition-opacity" />
      )}
    </button>
  )
}

const toneClass = (tone: 'default' | 'copper' | 'bad') =>
  tone === 'copper' ? 'text-copper' : tone === 'bad' ? 'text-vermillion' : 'text-bone-dim'

/* ---------------------------------------------------------------- panel */

export function Panel({
  label,
  meta,
  tone = 'default',
  actions,
  children,
  className,
  bodyClassName,
}: {
  label?: ReactNode
  meta?: ReactNode
  tone?: 'default' | 'fail' | 'raised'
  actions?: ReactNode
  children: ReactNode
  className?: string
  bodyClassName?: string
}) {
  return (
    <section
      className={cn(
        'border',
        tone === 'fail' ? 'border-vermillion' : 'border-rule',
        tone === 'raised' ? 'bg-ink-raised' : 'bg-ink-raised',
        className,
      )}
    >
      {(label || actions) && (
        <header
          className={cn(
            'app-label flex items-center justify-between gap-4 px-4 py-3 border-b',
            tone === 'fail' ? 'border-vermillion text-vermillion' : 'border-rule text-bone-faint',
          )}
        >
          <span className="flex items-center gap-3 min-w-0">
            <span className="truncate">{label}</span>
            {meta && <span className="text-bone-faint truncate">{meta}</span>}
          </span>
          {actions && <span className="flex items-center gap-2 shrink-0">{actions}</span>}
        </header>
      )}
      <div className={cn('p-4', bodyClassName)}>{children}</div>
    </section>
  )
}

/* ------------------------------------------------------------ page header */

export function PageHeader({
  title,
  subtitle,
  actions,
}: {
  title: string
  subtitle?: string
  actions?: ReactNode
}) {
  return (
    <header className="border-b border-rule pb-6 mb-8 flex flex-wrap items-end justify-between gap-4">
      <div className="min-w-0">
        <h1 className="app-title text-bone">{title}</h1>
        {subtitle && <p className="text-bone-dim mt-2 max-w-[68ch]">{subtitle}</p>}
      </div>
      {actions && <div className="flex flex-wrap items-center gap-2">{actions}</div>}
    </header>
  )
}

/* ----------------------------------------------------------- empty state */

export function Empty({
  title,
  hint,
  action,
}: {
  title: string
  hint?: string
  action?: ReactNode
}) {
  return (
    <div className="border border-rule bg-ink-raised px-6 py-16 text-center">
      {/* The one place headline scale appears in the app: there is nothing
          here to be dense about. */}
      <p className="text-bone text-[1.375rem] font-semibold leading-tight">{title}</p>
      {hint && <p className="text-bone-faint mt-3 max-w-[52ch] mx-auto">{hint}</p>}
      {action && <div className="mt-6 flex justify-center">{action}</div>}
    </div>
  )
}

/* --------------------------------------------------------------- metrics */

export function Metric({
  label,
  value,
  tone = 'default',
  hint,
  explain,
  to,
  search,
  linkLabel,
}: {
  label: string
  value: string
  tone?: 'default' | 'ok' | 'bad' | 'copper'
  hint?: string
  /** What the number counts, and over what window. Shown on hover and focus. */
  explain?: string
  /** Where the rows behind this number live. A figure you cannot open is a
      dead end, so every metric that has a list points at it. */
  to?: string
  search?: Record<string, unknown>
  linkLabel?: string
}) {
  const { card, bind } = useHoverCard()

  const figure = (
    <>
      <p className="app-label text-bone-faint flex items-center gap-1.5">
        <span className="truncate">{label}</span>
        {explain && <HelpCircle className="size-3 shrink-0 opacity-50" aria-hidden="true" />}
      </p>
      <p
        className={cn(
          'app-data mt-2 text-[1.375rem] leading-none',
          tone === 'ok' && 'text-verdigris',
          tone === 'bad' && 'text-vermillion',
          tone === 'copper' && 'text-copper',
          tone === 'default' && 'text-bone',
        )}
      >
        {value}
      </p>
      {hint && <p className="app-micro text-bone-faint mt-2 truncate">{hint}</p>}
    </>
  )

  const frame =
    'border-l border-rule pl-4 nth-[2n+1]:border-l-0 nth-[2n+1]:pl-0 md:nth-[2n+1]:border-l md:nth-[2n+1]:pl-4 md:nth-[3n+1]:border-l-0 md:nth-[3n+1]:pl-0 xl:nth-[3n+1]:border-l xl:nth-[3n+1]:pl-4 xl:first:border-l-0 xl:first:pl-0 min-w-0'

  /* The whole figure is the trigger — label, number and all. Hanging the
     explanation off a small mark inside the link put a button inside an anchor,
     which the parser unnests, and nothing appeared at all. */
  const hover = explain
    ? bind({
        title: label,
        rows: [
          { label: m.common_value(), value },
          { label: m.common_meaning(), value: explain, prose: true },
        ],
        linkLabel: to ? (linkLabel ?? m.common_open()) : undefined,
      })
    : {}

  return (
    <div className={frame}>
      {to ? (
        <Link
          to={to}
          search={search as never}
          aria-label={explain ? `${label}: ${value}. ${explain}` : undefined}
          className="block transition-colors hover:text-copper focus-visible:text-copper"
          {...hover}
        >
          {figure}
        </Link>
      ) : (
        <span className="block" aria-label={explain ? `${label}: ${value}. ${explain}` : undefined} {...hover}>
          {figure}
        </span>
      )}
      {card}
    </div>
  )
}

/* ---------------------------------------------------------------- fields */

export function Field({
  label,
  hint,
  error,
  children,
}: {
  label: string
  hint?: string
  error?: string
  children: ReactNode
}) {
  const messageId = `${useId()}-message`
  return (
    <label className="block">
      <span className="app-label text-bone-faint">{label}</span>
      {/* The message is wired to the control by id, so a screen reader reads
          the error with the field rather than as loose text after it. */}
      <div className="mt-2" aria-describedby={error || hint ? messageId : undefined}>
        {children}
      </div>
      {error ? (
        <span id={messageId} role="alert" className="app-micro text-vermillion mt-2 block">
          {error}
        </span>
      ) : hint ? (
        <span id={messageId} className="app-micro text-bone-faint mt-2 block max-w-[62ch]">
          {hint}
        </span>
      ) : null}
    </label>
  )
}

export function Input({ className, ...rest }: InputHTMLAttributes<HTMLInputElement>) {
  return (
    <input
      className={cn(
        'w-full bg-transparent text-bone border-0 border-b border-rule py-2',
        'placeholder:text-bone-faint focus:outline-none focus:border-copper',
        'transition-colors duration-150',
        className,
      )}
      {...rest}
    />
  )
}

export function Select({
  className,
  children,
  ...rest
}: SelectHTMLAttributes<HTMLSelectElement>) {
  return (
    <select
      className={cn(
        'app-label bg-ink-raised text-bone-dim border border-rule px-3 py-2',
        'hover:border-copper hover:text-copper focus:outline-none focus:border-copper',
        'transition-colors duration-150 cursor-pointer',
        className,
      )}
      {...rest}
    >
      {children}
    </select>
  )
}

/* ----------------------------------------------------------------- table */

export function Table({ children, className }: { children: ReactNode; className?: string }) {
  return (
    <div className="overflow-x-auto">
      <table className={cn('w-full app-data text-bone', className)}>{children}</table>
    </div>
  )
}

export function Th({
  children,
  className,
  ...rest
}: React.ThHTMLAttributes<HTMLTableCellElement>) {
  return (
    <th
      scope="col"
      className={cn(
        'app-label text-bone-faint text-left px-4 pb-3 border-b border-copper-deep whitespace-nowrap',
        className,
      )}
      {...rest}
    >
      {children}
    </th>
  )
}

export function Td({
  children,
  className,
  ...rest
}: React.TdHTMLAttributes<HTMLTableCellElement>) {
  return (
    <td
      className={cn('px-4 py-3 border-b border-rule align-middle whitespace-nowrap', className)}
      {...rest}
    >
      {children}
    </td>
  )
}
