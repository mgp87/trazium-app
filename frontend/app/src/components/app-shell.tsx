import { Link, useRouter, useRouterState } from '@tanstack/react-router'
import {
  ArrowLeft,
  BarChart3,
  Bell,
  CalendarClock,
  FileCode2,
  FolderKanban,
  Gauge,
  GitBranch,
  KeyRound,
  ListChecks,
  Logs,
  ScrollText,
  Settings2,
  ShieldCheck,
  ShieldHalf,
  SlidersHorizontal,
  Users,
  X,
} from 'lucide-react'
import { type ReactNode, useEffect, useRef } from 'react'
import type { AlertEvent, Org, Project, Viewer } from '#/lib/api/types'
import { setProjectScope, useProjectScope } from '#/lib/scope'
import { cn } from '#/lib/utils'
import { m } from '#/paraglide/messages'
import { getLocale, locales, setLocale } from '#/paraglide/runtime'
import { AlertsBell } from './alerts-bell'
import { ScopeSwitcher } from './scope-switcher'
import { UserMenu } from './user-menu'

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
type NavSection = { key: string; heading: () => string; items: NavItem[]; tone?: 'project' }

/* The project's own objects — everything whose list narrows to one project.
   Selecting a project moves these under its name; there is no organisation
   copy of the same links left behind to wonder about. */
const PROJECT_ITEMS: NavItem[] = [
  { to: '/', label: m.nav_overview, icon: Gauge },
  { to: '/runs', label: m.nav_runs, icon: ScrollText },
  { to: '/logs', label: m.nav_logs, icon: Logs },
  { to: '/usage', label: m.nav_usage, icon: BarChart3 },
  { to: '/approvals', label: m.nav_approvals, icon: ListChecks },
  { to: '/alerts', label: m.nav_alerts, icon: Bell },
  { to: '/workflows', label: m.nav_workflows, icon: FileCode2 },
  { to: '/schedules', label: m.nav_schedules, icon: CalendarClock },
]

const GOVERN_ITEMS: NavItem[] = [
  { to: '/admin', label: m.nav_setup, icon: ShieldHalf },
  { to: '/secrets', label: m.nav_secrets, icon: ShieldCheck },
  { to: '/members', label: m.nav_members, icon: Users },
  { to: '/tokens', label: m.nav_tokens, icon: KeyRound },
  { to: '/limits', label: m.nav_limits, icon: SlidersHorizontal },
]

/* Two menus, one truth. Without a project the sidebar reads as the
   organisation: operate across everything, define, govern. With one, the top
   section carries the project's name and its objects, and what remains below
   is only what a project cannot own. Same routes either way — the scope
   cookie decides what the lists hold, the menu says where you stand. */
function navSections(project: Project | null): NavSection[] {
  if (project) {
    return [
      { key: 'project', heading: () => project.name, items: PROJECT_ITEMS, tone: 'project' },
      {
        key: 'org',
        heading: m.nav_section_organisation,
        items: [
          { to: '/projects', label: m.nav_projects, icon: FolderKanban },
          { to: '/environments', label: m.nav_environments, icon: GitBranch },
        ],
      },
      { key: 'govern', heading: m.nav_section_govern, items: GOVERN_ITEMS },
    ]
  }
  return [
    {
      key: 'operate',
      heading: m.nav_section_operate,
      items: PROJECT_ITEMS.slice(0, 6),
    },
    {
      key: 'define',
      heading: m.nav_section_define,
      items: [
        { to: '/workflows', label: m.nav_workflows, icon: FileCode2 },
        { to: '/projects', label: m.nav_projects, icon: FolderKanban },
        { to: '/schedules', label: m.nav_schedules, icon: CalendarClock },
        { to: '/environments', label: m.nav_environments, icon: GitBranch },
      ],
    },
    { key: 'govern', heading: m.nav_section_govern, items: GOVERN_ITEMS },
  ]
}

/* Mobile has no sidebar, so this line is the only place the active project is
   named next to the content. On md+ the sidebar's project section already
   says it, and saying it twice is noise. */
function ScopeRibbon({ project }: { project: Project | null }) {
  const router = useRouter()
  if (!project) return null

  return (
    <p className="md:hidden flex flex-wrap items-center gap-x-3 gap-y-1 border-b border-copper-deep bg-copper/6 px-5 py-2">
      <span className="app-label text-copper inline-flex items-center gap-2 min-w-0">
        <FolderKanban className="size-3.5 shrink-0" strokeWidth={1.7} />
        <span className="truncate">{project.name}</span>
      </span>
      <button
        type="button"
        onClick={() => {
          setProjectScope(null)
          void router.invalidate()
        }}
        className="app-label inline-flex items-center gap-1.5 text-bone-dim hover:text-copper transition-colors ml-auto shrink-0"
      >
        <X className="size-3" />
        {m.scope_ribbon_clear()}
      </button>
    </p>
  )
}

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
  const router = useRouter()

  const scope = useProjectScope()
  const project = projects.find((p) => p.id === scope) ?? null
  const sections = navSections(project)

  const enterProject = (id: string) => {
    setProjectScope(id)
    void router.navigate({ to: '/' })
  }
  const leaveProject = () => {
    setProjectScope(null)
    void router.invalidate()
  }

  /* The mobile scroller is ~700px of destinations in a 336px strip, so the
     active item can sit off-screen and the operator cannot see where they
     are. Scroll it into view on navigation. */
  const activeRef = useRef<HTMLAnchorElement>(null)
  // biome-ignore lint/correctness/useExhaustiveDependencies: `pathname` is the trigger, not a capture — the effect must re-run on navigation and the body has nothing else to depend on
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

        <nav className="flex-1 overflow-y-auto py-6" aria-label={m.nav_main()}>
          {/* No project chosen: the projects are the first thing the menu
              offers, each one an entrance rather than a filter. */}
          {!project && projects.length > 0 && (
            <div className="mb-7">
              <p className="app-label text-bone-faint px-5 pb-2.5">{m.nav_section_projects()}</p>
              <ul>
                {projects.map((p) => (
                  <li key={p.id}>
                    <button
                      type="button"
                      onClick={() => enterProject(p.id)}
                      className="w-full text-left flex items-center gap-3 px-5 py-2.5 text-bone-dim hover:text-bone hover:bg-rule/40 transition-colors duration-150"
                    >
                      <FolderKanban className="size-4 shrink-0" strokeWidth={1.6} />
                      <span className="truncate">{p.name}</span>
                    </button>
                  </li>
                ))}
                <li>
                  <Link
                    to="/projects"
                    className="flex items-center gap-3 px-5 py-2.5 text-bone-faint hover:text-bone hover:bg-rule/40 transition-colors duration-150"
                  >
                    <Settings2 className="size-4 shrink-0" strokeWidth={1.6} />
                    <span>{m.scope_manage()}</span>
                  </Link>
                </li>
              </ul>
            </div>
          )}

          {sections.map((section) => (
            <div key={section.key} className="mb-7 last:mb-0">
              <p
                className={cn(
                  'app-label px-5 pb-2.5',
                  section.tone === 'project' ? 'text-copper' : 'text-bone-faint',
                )}
              >
                {section.tone === 'project' && (
                  <FolderKanban
                    className="size-3.5 shrink-0 inline-block mr-2 align-[-2px]"
                    strokeWidth={1.7}
                    aria-hidden="true"
                  />
                )}
                {section.heading()}
              </p>
              <ul className={cn(section.tone === 'project' && 'border-l border-copper-deep ml-5')}>
                {section.items.map((item) => {
                  const active = isActive(item.to)
                  const Icon = item.icon
                  const inset = section.tone === 'project'
                  return (
                    <li key={item.to}>
                      <Link
                        to={item.to}
                        aria-current={active ? 'page' : undefined}
                        className={cn(
                          'relative flex items-center gap-3 py-2.5 transition-colors duration-150',
                          inset ? 'px-4' : 'px-5',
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
                {section.tone === 'project' && (
                  <li>
                    <button
                      type="button"
                      onClick={leaveProject}
                      className="w-full text-left flex items-center gap-3 px-4 py-2.5 text-bone-faint hover:text-bone hover:bg-rule/40 transition-colors duration-150"
                    >
                      <ArrowLeft className="size-4 shrink-0" strokeWidth={1.6} />
                      <span>{m.scope_all()}</span>
                    </button>
                  </li>
                )}
              </ul>
            </div>
          ))}
        </nav>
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

          {/* A real fieldset rather than role="group": same grouping for a
              screen reader, one less ARIA attribute to keep honest. Its
              default border and padding are reset, not overridden. */}
          <fieldset className="flex items-center gap-1 m-0 p-0 border-0 min-w-0">
            <legend className="sr-only">{m.common_language()}</legend>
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
          </fieldset>

          <UserMenu viewer={viewer} />
        </header>

        {/* Mobile nav: the sidebar collapses to a ruled scroller rather than
            hiding navigation behind a menu the operator has to open. */}
        <nav
          className="md:hidden flex gap-1 overflow-x-auto border-b border-rule px-3 py-2"
          aria-label={m.nav_main()}
        >
          {sections
            .flatMap((s) => s.items)
            .map((item) => (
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
                  <span
                    className="absolute inset-x-0 bottom-0 h-0.5 bg-copper"
                    aria-hidden="true"
                  />
                )}
                {item.label()}
              </Link>
            ))}
        </nav>

        <ScopeRibbon project={project} />

        <main className="flex-1 px-5 md:px-8 py-8 min-w-0">{children}</main>

        {/* This notice used to live in the sidebar, which is `hidden md:flex` —
            so on a phone every number on screen was presented as real with
            nothing saying otherwise. It sits under the content instead, where
            it survives at every width. */}
        <footer className="border-t border-rule px-5 md:px-8 py-4">
          <p className="app-micro text-bone-faint leading-snug">{m.common_synthetic()}</p>
        </footer>
      </div>
    </div>
  )
}
