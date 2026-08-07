import { Link, useLocation, useNavigate, useParams } from '@tanstack/react-router'
import { Check, ChevronDown, FolderKanban } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import type { Project } from '#/lib/api/types'
import { cn } from '#/lib/utils'
import { m } from '#/paraglide/messages'

/* Which project the whole app is looking at — read from the URL, because the
   URL is the scope. Switching does not flip a filter: it navigates to the
   same logical page inside the chosen project's space, so the address bar,
   the menu and the lists can never disagree. */

/** The page tails that exist in both spaces. Anything deeper — a run id, a
    workflow slug — belongs to one project's record and maps to the overview. */
const TWIN_TAILS = new Set([
  'runs',
  'logs',
  'usage',
  'approvals',
  'alerts',
  'workflows',
  'schedules',
])

/** The current logical page: 'runs', 'usage', … or '' for the overview. */
function logicalTail(pathname: string, projectSlug: string | null): string {
  const here = pathname.replace(/^\/(es)(?=\/|$)/, '') || '/'
  const rest = projectSlug
    ? here.replace(new RegExp(`^/projects/${projectSlug}`), '')
    : here
  const first = rest.split('/').filter(Boolean)[0] ?? ''
  return TWIN_TAILS.has(first) ? first : ''
}

export function ScopeSwitcher({ projects }: { projects: Project[] }) {
  const navigate = useNavigate()
  const pathname = useLocation({ select: (l) => l.pathname })
  const { projectSlug } = useParams({ strict: false }) as { projectSlug?: string }
  const [open, setOpen] = useState(false)
  const wrapper = useRef<HTMLDivElement>(null)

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

  const current = projects.find((p) => p.slug === projectSlug)

  const choose = (target: Project | null) => {
    setOpen(false)
    const tail = logicalTail(pathname, projectSlug ?? null)
    if (target) {
      void navigate({
        to: `/projects/$projectSlug${tail ? `/${tail}` : ''}`,
        params: { projectSlug: target.slug },
      } as never)
    } else {
      void navigate({ to: tail ? `/${tail}` : '/' } as never)
    }
  }

  return (
    <div ref={wrapper} className="relative min-w-0">
      <button
        type="button"
        onClick={() => setOpen((v) => !v)}
        aria-expanded={open}
        aria-haspopup="true"
        className={cn(
          'app-label inline-flex items-center gap-2 border px-3 py-1.5 transition-colors min-w-0',
          current
            ? 'text-copper border-copper'
            : 'text-bone-dim border-rule hover:text-bone hover:border-rule-strong',
        )}
      >
        <FolderKanban className="size-3.5 shrink-0" strokeWidth={1.7} />
        <span className="truncate">{current ? current.name : m.scope_all()}</span>
        <ChevronDown className={cn('size-3 shrink-0 transition-transform', open && 'rotate-180')} />
      </button>

      {open && (
        <div className="absolute left-0 top-full mt-1 z-40 w-64 border border-copper-deep bg-ink-raised">
          <p className="app-micro text-bone-faint px-4 py-3 border-b border-rule leading-snug">
            {m.scope_hint()}
          </p>

          <ul>
            <li className="border-b border-rule">
              <ScopeOption
                label={m.scope_all()}
                meta={m.scope_all_meta()}
                active={!current}
                onClick={() => choose(null)}
              />
            </li>
            {projects.map((project) => (
              <li key={project.id} className="border-b border-rule">
                <ScopeOption
                  label={project.name}
                  meta={m.projects_workflow_count({
                    count: String(project.workflows.length),
                  })}
                  active={current?.id === project.id}
                  onClick={() => choose(project)}
                />
              </li>
            ))}
          </ul>

          <div className="px-4 py-3">
            <Link
              to="/projects"
              onClick={() => setOpen(false)}
              className="app-label text-copper hover:text-copper-bright transition-colors"
            >
              {m.scope_manage()}
            </Link>
          </div>
        </div>
      )}
    </div>
  )
}

function ScopeOption({
  label,
  meta,
  active,
  onClick,
}: {
  label: string
  meta: string
  active: boolean
  onClick: () => void
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      aria-current={active ? 'true' : undefined}
      className={cn(
        'w-full text-left px-4 py-2.5 flex items-center gap-3 transition-colors',
        active ? 'bg-copper/8' : 'hover:bg-rule/40',
      )}
    >
      <Check className={cn('size-3.5 shrink-0', active ? 'text-copper' : 'opacity-0')} />
      <span className="min-w-0">
        <span className={cn('block truncate', active ? 'text-copper' : 'text-bone')}>{label}</span>
        <span className="app-micro text-bone-faint block truncate">{meta}</span>
      </span>
    </button>
  )
}
