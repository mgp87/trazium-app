import { Link } from '@tanstack/react-router'
import { ChevronDown, LogOut, SlidersHorizontal, UserRound } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import type { Viewer } from '#/lib/api/types'
import { cn } from '#/lib/utils'
import { m } from '#/paraglide/messages'
import { Avatar } from './avatar'

/* The account menu.

   Sign out used to sit in the header as a permanently visible link, which gave
   the most destructive action in the bar the same weight as the language
   toggle. It lives here now, one deliberate click behind the person's own
   name, under the two things they open far more often. */
export function UserMenu({ viewer }: { viewer: Viewer }) {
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

  const item =
    'flex items-center gap-3 px-4 py-2.5 text-bone-dim hover:bg-rule/40 hover:text-bone transition-colors'

  return (
    <div ref={wrapper} className="relative">
      <button
        type="button"
        onClick={() => setOpen((v) => !v)}
        aria-expanded={open}
        aria-haspopup="true"
        className="flex items-center gap-2.5 text-bone-dim hover:text-copper transition-colors min-w-0"
      >
        <Avatar name={viewer.name} src={viewer.avatarUrl} size="sm" />
        <span className="app-label truncate hidden lg:inline">{viewer.name}</span>
        <ChevronDown className={cn('size-3 shrink-0 transition-transform', open && 'rotate-180')} />
      </button>

      {open && (
        <div className="absolute right-0 top-full mt-2 z-40 w-60 border border-copper-deep bg-ink-raised">
          <div className="px-4 py-3 border-b border-rule min-w-0">
            <p className="text-bone truncate">{viewer.name}</p>
            <p className="app-micro text-bone-faint truncate mt-0.5">{viewer.email}</p>
          </div>

          <Link to="/profile" onClick={() => setOpen(false)} className={item}>
            <UserRound className="size-4 shrink-0" strokeWidth={1.6} />
            {m.nav_profile()}
          </Link>

          <Link to="/admin" onClick={() => setOpen(false)} className={item}>
            <SlidersHorizontal className="size-4 shrink-0" strokeWidth={1.6} />
            {m.nav_setup()}
          </Link>

          {/* Not localised: this is a server route, and a locale prefix in
              front of it matches nothing. */}
          <a
            href="/api/auth/sign-out"
            className={cn(item, 'border-t border-rule text-bone-faint hover:text-vermillion')}
          >
            <LogOut className="size-4 shrink-0" strokeWidth={1.6} />
            {m.user_signout()}
          </a>
        </div>
      )}
    </div>
  )
}
