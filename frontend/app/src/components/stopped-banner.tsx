import { Link } from '@tanstack/react-router'
import { OctagonX } from 'lucide-react'
import { useEffect, useState } from 'react'
import { listSwitches } from '#/lib/api/client'
import type { KillSwitch } from '#/lib/api/types'
import { m } from '#/paraglide/messages'

/* Something is stopped, and every page has to say so.

   A kill-switch that is only visible on the page where it was engaged is a
   kill-switch somebody forgets about — and the shape of that mistake is
   specific: an engineer spends an afternoon debugging why their workflow
   "silently stopped triggering" when the answer is that a colleague stopped
   the organisation this morning and said why.

   So it is a band across the top of everything, it names the reason in the
   words of whoever wrote it, and it links to the place it can be released.

   It fetches once and does not poll. A banner that arrives a few seconds late
   is fine; a request every five seconds from every open tab, forever, to
   report a thing that is almost never true, is not. */

export function StoppedBanner() {
  const [live, setLive] = useState<KillSwitch[]>([])

  useEffect(() => {
    let mounted = true
    listSwitches()
      .then((all) => {
        if (mounted) setLive(all.filter((s) => s.disarmedAt === null))
      })
      /* Silent on purpose. This is a notice about something else being wrong;
         a notice that itself shouts when it cannot load would be noise on top
         of whatever the person actually came here to do. */
      .catch(() => {})
    return () => {
      mounted = false
    }
  }, [])

  if (live.length === 0) return null

  return (
    // `output` rather than a div with role="status": it is the live region the
    // platform already has, and it announces itself without being told to.
    <output className="block border-b border-vermillion bg-vermillion/12 px-5 md:px-8 py-2.5">
      <div className="flex items-baseline gap-3 flex-wrap">
        <OctagonX className="size-4 text-vermillion shrink-0 self-center" aria-hidden="true" />
        {live.map((s) => (
          <p key={s.id} className="app-data text-vermillion min-w-0">
            {s.scope === 'org'
              ? m.banner_org_stopped()
              : m.banner_scope_stopped({ scope: s.scope, target: s.target ?? '' })}
            <span className="text-bone-dim font-normal"> — {s.reason}</span>
          </p>
        ))}
        <Link
          to="/command"
          className="app-micro text-vermillion underline underline-offset-2 ml-auto shrink-0"
        >
          {m.banner_manage()}
        </Link>
      </div>
    </output>
  )
}
