import { Link, useParams, useRouterState } from '@tanstack/react-router'
import {
  ArrowLeft,
  BarChart3,
  Bell,
  CalendarClock,
  Disc,
  FileCode2,
  FolderKanban,
  Gauge,
  GitBranch,
  KeyRound,
  ListChecks,
  Logs,
  OctagonX,
  ScrollText,
  Settings2,
  ShieldCheck,
  ShieldHalf,
  SlidersHorizontal,
  Users,
  X,
} from 'lucide-react'
import { type ReactNode, useEffect, useRef } from 'react'
import { StoppedBanner } from '#/components/stopped-banner'
import type { AlertEvent, Org, Project, Viewer } from '#/lib/api/types'
import { cn } from '#/lib/utils'
import { m } from '#/paraglide/messages'
import { getLocale, locales, setLocale } from '#/paraglide/runtime'
import { AlertsBell } from './alerts-bell'
import { OrgSwitcher } from './org-switcher'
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

type NavItem = {
  to: string
  /** A number worth interrupting somebody for. Nothing renders when zero. */
  badge?: number
  /** Path params for `to`, and the resolved pathname for active-matching. */
  params?: Record<string, string>
  href: string
  /** Active on exact match only — index pages, whose path prefixes everything. */
  exact?: boolean
  label: () => string
  icon: typeof Gauge
}
type NavSection = { key: string; heading: () => string; items: NavItem[]; tone?: 'project' }

const org = (to: string, label: () => string, icon: typeof Gauge, exact = false): NavItem => ({
  to,
  href: to,
  exact,
  label,
  icon,
})

/* The project's own objects — everything whose list narrows to one project.
   Selecting a project moves these under its name; there is no organisation
   copy of the same links left behind to wonder about. */
const PAGES: { tail: string; label: () => string; icon: typeof Gauge }[] = [
  { tail: '', label: m.nav_overview, icon: Gauge },
  { tail: '/runs', label: m.nav_runs, icon: ScrollText },
  { tail: '/logs', label: m.nav_logs, icon: Logs },
  { tail: '/usage', label: m.nav_usage, icon: BarChart3 },
  { tail: '/approvals', label: m.nav_approvals, icon: ListChecks },
  { tail: '/alerts', label: m.nav_alerts, icon: Bell },
  { tail: '/workflows', label: m.nav_workflows, icon: FileCode2 },
  { tail: '/schedules', label: m.nav_schedules, icon: CalendarClock },
  { tail: '/cassettes', label: m.nav_cassettes, icon: Disc },
]

const GOVERN_ITEMS: NavItem[] = [
  org('/admin', m.nav_setup, ShieldHalf),
  org('/command', m.nav_command, OctagonX),
  org('/secrets', m.nav_secrets, ShieldCheck),
  org('/members', m.nav_members, Users),
  org('/tokens', m.nav_tokens, KeyRound),
  org('/limits', m.nav_limits, SlidersHorizontal),
]

/* Two menus, one truth — and now one URL space each. Without a project the
   sidebar reads as the organisation. With one, the top section carries the
   project's name and links into /projects/$slug/…; what remains below is only
   what a project cannot own. The URL is the scope; the menu says where you
   stand. */
function navSections(project: Project | null, approvals: number): NavSection[] {
  /* `/projects` is exact-match: inside /projects/hiring/… the org "Projects"
     item must not light up — the project section already carries the state. */
  const projectsItem = org('/projects', m.nav_projects, FolderKanban, true)

  if (project) {
    return [
      {
        key: 'project',
        heading: () => project.name,
        tone: 'project',
        items: PAGES.map((p) => ({
          to: `/projects/$projectSlug${p.tail}`,
          params: { projectSlug: project.slug },
          href: `/projects/${project.slug}${p.tail}`,
          exact: p.tail === '',
          label: p.label,
          icon: p.icon,
          /* The count is the organisation's. Inside a project it still says
             how many decisions are waiting on this person overall, because a
             badge that went quiet when somebody narrowed their view would hide
             the one thing that waits on them. */
          badge: p.tail === '/approvals' ? approvals : undefined,
        })),
      },
      {
        key: 'org',
        heading: m.nav_section_organisation,
        items: [projectsItem, org('/environments', m.nav_environments, GitBranch)],
      },
      { key: 'govern', heading: m.nav_section_govern, items: GOVERN_ITEMS },
    ]
  }
  return [
    {
      key: 'operate',
      heading: m.nav_section_operate,
      items: PAGES.slice(0, 6).map((p) => ({
        to: p.tail || '/',
        href: p.tail || '/',
        exact: p.tail === '',
        label: p.label,
        icon: p.icon,
        badge: p.tail === '/approvals' ? approvals : undefined,
      })),
    },
    {
      key: 'define',
      heading: m.nav_section_define,
      items: [
        org('/workflows', m.nav_workflows, FileCode2),
        projectsItem,
        org('/schedules', m.nav_schedules, CalendarClock),
        org('/environments', m.nav_environments, GitBranch),
      ],
    },
    { key: 'govern', heading: m.nav_section_govern, items: GOVERN_ITEMS },
  ]
}

/* Mobile has no sidebar, so this line is the only place the active project is
   named next to the content. On md+ the sidebar's project section already
   says it, and saying it twice is noise. */
function ScopeRibbon({ project }: { project: Project | null }) {
  if (!project) return null

  return (
    <p className="md:hidden flex flex-wrap items-center gap-x-3 gap-y-1 border-b border-copper-deep bg-copper/6 px-5 py-2">
      <span className="app-label text-copper inline-flex items-center gap-2 min-w-0">
        <FolderKanban className="size-3.5 shrink-0" strokeWidth={1.7} />
        <span className="truncate">{project.name}</span>
      </span>
      <Link
        to="/"
        className="app-label inline-flex items-center gap-1.5 text-bone-dim hover:text-copper transition-colors ml-auto shrink-0"
      >
        <X className="size-3" />
        {m.scope_ribbon_clear()}
      </Link>
    </p>
  )
}

export function AppShell({
  children,
  org,
  sessionOrgId,
  alerts,
  approvals,
  viewer,
  projects,
}: {
  children: ReactNode
  org: Org
  /** The WorkOS organisation the session holds, for the switcher. */
  sessionOrgId: string | null
  alerts: AlertEvent[]
  /** Decisions waiting on this person, for the sidebar. */
  approvals: number
  viewer: Viewer
  projects: Project[]
}) {
  const pathname = useRouterState({ select: (s) => s.location.pathname })
  const locale = getLocale()

  /* The URL is the scope: inside /projects/$projectSlug the shell shows that
     project's menu, and nothing else has to be remembered anywhere. */
  const { projectSlug } = useParams({ strict: false }) as { projectSlug?: string }
  const project = projects.find((p) => p.slug === projectSlug) ?? null
  const sections = navSections(project, approvals)

  /* The mobile scroller is ~700px of destinations in a 336px strip, so the
     active item can sit off-screen and the operator cannot see where they
     are. Scroll it into view on navigation. */
  const activeRef = useRef<HTMLAnchorElement>(null)
  // biome-ignore lint/correctness/useExhaustiveDependencies: `pathname` is the trigger, not a capture — the effect must re-run on navigation and the body has nothing else to depend on
  useEffect(() => {
    activeRef.current?.scrollIntoView({ inline: 'center', block: 'nearest' })
  }, [pathname])

  /* The scope used to be a cookie. One line retires it for anyone who still
     carries it — old scoped sessions simply land on the org views, which are
     valid, so there is nothing to redirect. */
  useEffect(() => {
    // biome-ignore lint/suspicious/noDocumentCookie: a one-line expiry of the retired cookie; cookieStore is Chromium-only
    document.cookie = 'trz_scope=; path=/; max-age=0; samesite=lax'
  }, [])

  const isActive = (item: NavItem) => {
    const here = pathname.replace(/^\/(es)(?=\/|$)/, '') || '/'
    return item.exact ? here === item.href : here.startsWith(item.href)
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
              offers, each one an entrance rather than a filter — and a real
              link now, so it can be opened in a tab or sent to a colleague. */}
          {!project && projects.length > 0 && (
            <div className="mb-7">
              <p className="app-label text-bone-faint px-5 pb-2.5">{m.nav_section_projects()}</p>
              <ul>
                {projects.map((p) => (
                  <li key={p.id}>
                    <Link
                      to="/projects/$projectSlug"
                      params={{ projectSlug: p.slug }}
                      className="flex items-center gap-3 px-5 py-2.5 text-bone-dim hover:text-bone hover:bg-rule/40 transition-colors duration-150"
                    >
                      <FolderKanban className="size-4 shrink-0" strokeWidth={1.6} />
                      <span className="truncate">{p.name}</span>
                    </Link>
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
                  const active = isActive(item)
                  const Icon = item.icon
                  const inset = section.tone === 'project'
                  return (
                    <li key={item.href}>
                      <Link
                        to={item.to}
                        params={item.params as never}
                        /* Link computes its own aria-current with fuzzy
                           matching; align it with ours or the index items
                           read as active for the whole subtree. */
                        activeOptions={{ exact: item.exact ?? false }}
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
                        {/* Only when there is something to say. A badge that
                            shows a zero is a badge people learn to skip. */}
                        {item.badge ? (
                          <span className="app-micro ml-auto shrink-0 border border-copper-deep text-copper px-1.5">
                            {item.badge}
                          </span>
                        ) : null}
                      </Link>
                    </li>
                  )
                })}
                {section.tone === 'project' && (
                  <li>
                    <Link
                      to="/"
                      className="flex items-center gap-3 px-4 py-2.5 text-bone-faint hover:text-bone hover:bg-rule/40 transition-colors duration-150"
                    >
                      <ArrowLeft className="size-4 shrink-0" strokeWidth={1.6} />
                      <span>{m.scope_all()}</span>
                    </Link>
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
          <OrgSwitcher org={org} sessionOrgId={sessionOrgId} />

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
                key={item.href}
                to={item.to}
                params={item.params as never}
                ref={isActive(item) ? activeRef : undefined}
                activeOptions={{ exact: item.exact ?? false }}
                className={cn(
                  'app-label relative whitespace-nowrap px-3 py-2 min-h-11 flex items-center transition-colors',
                  isActive(item) ? 'text-copper' : 'text-bone-dim',
                )}
              >
                {isActive(item) && (
                  <span
                    className="absolute inset-x-0 bottom-0 h-0.5 bg-copper"
                    aria-hidden="true"
                  />
                )}
                {item.label()}
              </Link>
            ))}
        </nav>

        {/* Above everything, because a run refusing to start looks exactly
            like a broken trigger until you know somebody pressed stop. */}
        <StoppedBanner />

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
