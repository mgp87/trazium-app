import { Link, useRouterState } from '@tanstack/react-router'
import {
  BarChart3,
  Bell,
  CalendarClock,
  FileCode2,
  FolderKanban,
  GitBranch,
  Gauge,
  KeyRound,
  Logs,
  ListChecks,
  ScrollText,
  ShieldCheck,
  ShieldHalf,
  SlidersHorizontal,
  Users,
} from 'lucide-react'
import { useEffect, useRef, type ReactNode } from 'react'
import type { AlertEvent, Org, Project, Viewer } from '#/lib/api/types'
import { AlertsBell } from './alerts-bell'
import { ScopeSwitcher } from './scope-switcher'
import { UserMenu } from './user-menu'
import { cn } from '#/lib/utils'
import { m } from '#/paraglide/messages'
import { getLocale, locales, setLocale } from '#/paraglide/runtime'

/** The Trazium mark, from the brand asset set. */
function Mark({ className }: { className?: string }) {
  return (
    <img
      className={className}
      src="/favicon-96x96.png"
      width={18}
      height={18}
      alt=""
      aria-hidden="true"
    />
  )
}

type NavItem = { to: string; label: () => string; icon: typeof Gauge }

const SECTIONS: { heading: () => string; items: NavItem[] }[] = [
  {
    heading: m.nav_section_operate,
    items: [
      { to: '/', label: m.nav_overview, icon: Gauge },
      { to: '/runs', label: m.nav_runs, icon: ScrollText },
      { to: '/logs', label: m.nav_logs, icon: Logs },
      { to: '/usage', label: m.nav_usage, icon: BarChart3 },
      { to: '/approvals', label: m.nav_approvals, icon: ListChecks },
      { to: '/alerts', label: m.nav_alerts, icon: Bell },
    ],
  },
  {
    heading: m.nav_section_define,
    items: [
      { to: '/workflows', label: m.nav_workflows, icon: FileCode2 },
      { to: '/projects', label: m.nav_projects, icon: FolderKanban },
      { to: '/schedules', label: m.nav_schedules, icon: CalendarClock },
      { to: '/environments', label: m.nav_environments, icon: GitBranch },
    ],
  },
  {
    heading: m.nav_section_govern,
    items: [
      { to: '/admin', label: m.nav_setup, icon: ShieldHalf },
      { to: '/secrets', label: m.nav_secrets, icon: ShieldCheck },
      { to: '/members', label: m.nav_members, icon: Users },
      { to: '/tokens', label: m.nav_tokens, icon: KeyRound },
      { to: '/limits', label: m.nav_limits, icon: SlidersHorizontal },
    ],
  },
]

export function AppShell({
  children,
  org,
  alerts,
  viewer,
  projects,
}: {
  children: ReactNode
  org: Org
  alerts: AlertEvent[]
  viewer: Viewer
  projects: Project[]
}) {
  const pathname = useRouterState({ select: (s) => s.location.pathname })
  const locale = getLocale()

  /* The mobile scroller is ~700px of destinations in a 336px strip, so the
     active item can sit off-screen and the operator cannot see where they
     are. Scroll it into view on navigation. */
  const activeRef = useRef<HTMLAnchorElement>(null)
  useEffect(() => {
    activeRef.current?.scrollIntoView({ inline: 'center', block: 'nearest' })
  }, [pathname])

  const isActive = (to: string) => {
    const here = pathname.replace(/^\/(es)(?=\/|$)/, '') || '/'
    return to === '/' ? here === '/' : here.startsWith(to)
  }

  return (
    <div className="min-h-screen grid grid-cols-1 md:grid-cols-[236px_minmax(0,1fr)]">
      {/* ------------------------------------------------------- sidebar */}
      <aside className="hidden md:flex flex-col border-r border-rule bg-ink-deep sticky top-0 h-screen">
        <div className="flex items-center gap-2.5 px-5 h-[57px] border-b border-rule shrink-0">
          <Mark className="text-copper shrink-0" />
          <span className="font-extrabold text-[0.9375rem] tracking-[0.18em] uppercase text-bone [font-variation-settings:'wdth'_118]">
            Trazium
          </span>
        </div>

        <nav className="flex-1 overflow-y-auto py-6" aria-label={m.nav_section_operate()}>
          {SECTIONS.map((section) => (
            <div key={section.heading()} className="mb-7 last:mb-0">
              <p className="app-label text-bone-faint px-5 pb-2.5">{section.heading()}</p>
              <ul>
                {section.items.map((item) => {
                  const active = isActive(item.to)
                  const Icon = item.icon
                  return (
                    <li key={item.to}>
                      <Link
                        to={item.to}
                        aria-current={active ? 'page' : undefined}
                        className={cn(
                          'relative flex items-center gap-3 px-5 py-2.5 transition-colors duration-150',
                          active
                            ? 'text-copper bg-copper/6'
                            : 'text-bone-dim hover:text-bone hover:bg-rule/40',
                        )}
                      >
                        {active && (
                          <span
                            className="absolute inset-y-0 left-0 w-0.5 bg-copper"
                            aria-hidden="true"
                          />
                        )}
                        <Icon className="size-4 shrink-0" strokeWidth={1.6} />
                        <span>{item.label()}</span>
                      </Link>
                    </li>
                  )
                })}
              </ul>
            </div>
          ))}
        </nav>

        <div className="border-t border-rule px-5 py-4 shrink-0">
          <p className="app-micro text-bone-faint leading-snug">{m.common_synthetic()}</p>
        </div>
      </aside>

      {/* -------------------------------------------------------- content */}
      <div className="min-w-0 flex flex-col">
        <header className="sticky top-0 z-10 min-h-[57px] shrink-0 border-b border-rule bg-ink/95 flex flex-wrap items-center gap-x-4 gap-y-1 px-5 py-2 sm:py-0 sm:h-[57px] sm:flex-nowrap">
          {/* One organisation today, so this states which one rather than
              offering a switch that goes nowhere. */}
          <p className="app-label flex items-center gap-2 min-w-0">
            <span className="text-bone truncate">{org.name}</span>
            <span className="text-bone-faint hidden sm:inline">{org.plan}</span>
          </p>

          <ScopeSwitcher projects={projects} />

          <div className="ml-auto">
            <AlertsBell alerts={alerts} />
          </div>

          <div className="flex items-center gap-1" role="group" aria-label={m.common_language()}>
            {locales.map((l) => (
              <button
                key={l}
                type="button"
                onClick={() => setLocale(l)}
                aria-pressed={l === locale}
                className={cn(
                  'app-label px-2 py-1 border transition-colors duration-150',
                  l === locale
                    ? 'text-copper border-copper'
                    : 'text-bone-faint border-transparent hover:text-bone',
                )}
              >
                {l.toUpperCase()}
              </button>
            ))}
          </div>

          <UserMenu viewer={viewer} />
        </header>

        {/* Mobile nav: the sidebar collapses to a ruled scroller rather than
            hiding navigation behind a menu the operator has to open. */}
        <nav
          className="md:hidden flex gap-1 overflow-x-auto border-b border-rule px-3 py-2"
          aria-label={m.nav_section_operate()}
        >
          {SECTIONS.flatMap((s) => s.items).map((item) => (
            <Link
              key={item.to}
              to={item.to}
              ref={isActive(item.to) ? activeRef : undefined}
              aria-current={isActive(item.to) ? 'page' : undefined}
              className={cn(
                'app-label relative whitespace-nowrap px-3 py-2 min-h-11 flex items-center transition-colors',
                isActive(item.to) ? 'text-copper' : 'text-bone-dim',
              )}
            >
              {isActive(item.to) && (
                <span className="absolute inset-x-0 bottom-0 h-0.5 bg-copper" aria-hidden="true" />
              )}
              {item.label()}
            </Link>
          ))}
        </nav>

        <main className="flex-1 px-5 md:px-8 py-8 min-w-0">{children}</main>
      </div>
    </div>
  )
}
