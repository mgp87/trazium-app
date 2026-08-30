import { Check, ChevronDown } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import type { Membership } from '#/lib/api/session'
import { listMemberships, switchOrganization } from '#/lib/api/session'
import type { Org } from '#/lib/api/types'
import { cn } from '#/lib/utils'
import { m } from '#/paraglide/messages'

/* Which organisation this session is in, and how to leave it.

   The switch is the session's, not the screen's. The API reads the session's
   organisation to decide the tenant, so nothing here holds a "current org" of
   its own that could disagree with the token being sent — the page reloads
   into the new one rather than re-rendering with it.

   The list is fetched when the menu opens rather than with the shell: most
   people belong to one organisation and will never open this, and a WorkOS
   round trip per page load to tell them so is a round trip nobody asked for. */
export function OrgSwitcher({ org, sessionOrgId }: { org: Org; sessionOrgId: string | null }) {
  const [open, setOpen] = useState(false)
  const [orgs, setOrgs] = useState<Membership[] | null>(null)
  const [busy, setBusy] = useState<string | null>(null)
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

  useEffect(() => {
    if (!open || orgs) return
    let live = true
    listMemberships().then((rows) => live && setOrgs(rows))
    return () => {
      live = false
    }
  }, [open, orgs])

  const switchTo = async (organizationId: string) => {
    setBusy(organizationId)
    await switchOrganization({ data: { organizationId } })
    /* A full load, not a router invalidation: the session cookie changed, and
       every loader on the page was resolved against the old tenant. */
    window.location.href = '/'
  }

  return (
    <div ref={wrapper} className="relative min-w-0">
      <button
        type="button"
        onClick={() => setOpen((v) => !v)}
        aria-expanded={open}
        aria-haspopup="true"
        aria-label={m.org_switch()}
        className="app-label flex items-center gap-2 min-w-0 text-bone-dim hover:text-copper transition-colors"
      >
        <span className="text-bone truncate">{org.name}</span>
        <span className="text-bone-faint hidden sm:inline">{org.plan}</span>
        <ChevronDown className={cn('size-3 shrink-0 transition-transform', open && 'rotate-180')} />
      </button>

      {open && (
        <div className="absolute left-0 top-full mt-2 z-40 w-64 border border-copper-deep bg-ink-raised">
          <p className="app-label text-bone-faint px-4 py-2.5 border-b border-rule">
            {m.org_switch()}
          </p>

          {orgs === null ? (
            <p className="app-micro text-bone-faint px-4 py-3">{m.common_loading()}</p>
          ) : (
            <ul>
              {orgs.map((row) => {
                /* By id, against the session's own organisation: our row for
                   the same tenant has a different id, and two organisations
                   are allowed to share a name. */
                const current = row.id === sessionOrgId
                return (
                  <li key={row.id}>
                    <button
                      type="button"
                      disabled={current || busy !== null}
                      onClick={() => void switchTo(row.id)}
                      className={cn(
                        'w-full text-left flex items-center gap-3 px-4 py-2.5 transition-colors',
                        current
                          ? 'text-bone'
                          : 'text-bone-dim hover:bg-rule/40 hover:text-bone disabled:opacity-50',
                      )}
                    >
                      <Check
                        className={cn('size-3.5 shrink-0', current ? 'text-copper' : 'opacity-0')}
                        strokeWidth={1.6}
                      />
                      <span className="truncate min-w-0 flex-1">{row.name}</span>
                      {busy === row.id && (
                        <span className="app-micro text-bone-faint">{m.org_switching()}</span>
                      )}
                    </button>
                  </li>
                )
              })}
            </ul>
          )}
        </div>
      )}
    </div>
  )
}
