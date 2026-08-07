import { Link, useRouter } from '@tanstack/react-router'
import { Bell, Check, Trash2, X } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import { acknowledgeAlert, acknowledgeAllAlerts, clearAlerts, deleteAlert } from '#/lib/api/client'
import type { AlertEvent } from '#/lib/api/types'
import { relative } from '#/lib/format'
import { useSpace } from '#/lib/space'
import { cn } from '#/lib/utils'
import { m } from '#/paraglide/messages'
import { getLocale } from '#/paraglide/runtime'
import { Btn } from './ui'

/* The inbox, one click from anywhere.

   It is a summary, not a second alerts page: enough of each firing to decide
   whether to stop what you are doing, plus the two actions you actually take
   from a notification list — mark it read, or get rid of it. Anything more
   (why it fired, what the rule is) is a link away. */
export function AlertsBell({ alerts }: { alerts: AlertEvent[] }) {
  const router = useRouter()
  const locale = getLocale()
  const space = useSpace()
  const [open, setOpen] = useState(false)
  const wrapper = useRef<HTMLDivElement>(null)

  const unread = alerts.filter((a) => !a.acknowledgedBy).length

  /* Close on outside click and on Escape — a panel that only closes by
     clicking its own button is a panel people leave open. */
  useEffect(() => {
    if (!open) return
    const onDown = (e: MouseEvent) => {
      if (!wrapper.current?.contains(e.target as Node)) setOpen(false)
    }
    const onKey = (e: KeyboardEvent) => e.key === 'Escape' && setOpen(false)
    document.addEventListener('mousedown', onDown)
    document.addEventListener('keydown', onKey)
    return () => {
      document.removeEventListener('mousedown', onDown)
      document.removeEventListener('keydown', onKey)
    }
  }, [open])

  const after = async (action: Promise<void>) => {
    await action
    router.invalidate()
  }

  return (
    <div ref={wrapper} className="relative">
      <button
        type="button"
        onClick={() => setOpen((v) => !v)}
        aria-expanded={open}
        aria-haspopup="true"
        className="app-label inline-flex items-center gap-2 text-bone-dim hover:text-copper transition-colors"
      >
        <Bell className="size-4" strokeWidth={1.6} />
        <span className="sr-only sm:not-sr-only">{m.nav_alerts()}</span>
        {unread > 0 && (
          <span className="app-micro text-vermillion border border-vermillion px-1.5 leading-5">
            {unread}
          </span>
        )}
      </button>

      {open && (
        <div className="absolute right-0 top-full mt-2 z-40 w-[min(24rem,calc(100vw-2rem))] border border-copper-deep bg-ink-raised">
          <header className="flex items-center justify-between gap-3 px-4 py-3 border-b border-rule">
            <span className="app-label text-bone-faint">
              {unread > 0 ? m.alerts_unacked({ count: String(unread) }) : m.alerts_all_read()}
            </span>
            <button
              type="button"
              onClick={() => setOpen(false)}
              aria-label={m.common_close()}
              className="text-bone-faint hover:text-copper transition-colors"
            >
              <X className="size-4" />
            </button>
          </header>

          {alerts.length === 0 ? (
            <p className="text-bone-faint px-4 py-8 text-center">{m.alerts_history_empty()}</p>
          ) : (
            <ul className="max-h-[60vh] overflow-y-auto">
              {alerts.slice(0, 12).map((alert) => (
                <li
                  key={alert.id}
                  className={cn(
                    'border-b border-rule last:border-b-0 px-4 py-3 flex items-start gap-3',
                    alert.acknowledgedBy && 'opacity-55',
                  )}
                >
                  <span
                    className={cn(
                      'mt-1.5 size-1.5 shrink-0',
                      alert.severity === 'critical'
                        ? 'bg-vermillion'
                        : alert.severity === 'warning'
                          ? 'bg-copper'
                          : 'bg-rule-strong',
                    )}
                    aria-hidden="true"
                  />

                  <span className="min-w-0 flex-1">
                    <span className="block text-bone leading-snug">{alert.message}</span>
                    <span className="app-micro text-bone-faint block mt-1">
                      {alert.ruleName} · {relative(alert.firedAt, locale)}
                    </span>
                  </span>

                  <span className="flex items-center gap-1 shrink-0">
                    {!alert.acknowledgedBy && (
                      <button
                        type="button"
                        aria-label={m.alerts_ack()}
                        title={m.alerts_ack()}
                        onClick={() => void after(acknowledgeAlert(alert.id))}
                        className="text-bone-faint hover:text-verdigris transition-colors p-1"
                      >
                        <Check className="size-3.5" />
                      </button>
                    )}
                    <button
                      type="button"
                      aria-label={m.alerts_delete()}
                      title={m.alerts_delete()}
                      onClick={() => void after(deleteAlert(alert.id))}
                      className="text-bone-faint hover:text-vermillion transition-colors p-1"
                    >
                      <Trash2 className="size-3.5" />
                    </button>
                  </span>
                </li>
              ))}
            </ul>
          )}

          <footer className="flex flex-wrap items-center gap-2 px-4 py-3 border-t border-rule">
            <Btn
              size="sm"
              variant="quiet"
              disabled={unread === 0}
              onClick={() => void after(acknowledgeAllAlerts())}
            >
              {m.alerts_ack_all()}
            </Btn>
            <Btn
              size="sm"
              variant="quiet"
              disabled={alerts.length === 0}
              onClick={() => void after(clearAlerts())}
            >
              {m.alerts_delete_all()}
            </Btn>
            <Link
              to={space.alerts.to}
              params={space.alerts.params as never}
              onClick={() => setOpen(false)}
              className="app-label text-copper hover:text-copper-bright transition-colors ml-auto"
            >
              {m.alerts_open_all()}
            </Link>
          </footer>
        </div>
      )}
    </div>
  )
}
