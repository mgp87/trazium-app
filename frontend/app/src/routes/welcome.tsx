import { createFileRoute, redirect } from '@tanstack/react-router'
import { useState } from 'react'
import { Btn } from '#/components/ui'
import { createOrganization, getProfile } from '#/lib/api/session'
import { m } from '#/paraglide/messages'

/* Signed in, belonging to nothing.

   Every table in this product is behind a tenant, so a person with no
   organisation can reach nothing at all — not an empty state, not a partial
   view, nothing. Naming one is therefore the only thing this page offers, and
   the moment it exists the session moves into it: the API's first request
   creates the tenant row and makes them its owner.

   Somebody who already belongs somewhere has no business here, so they are
   sent on rather than shown a form that would make them a second tenant by
   accident. */
export const Route = createFileRoute('/welcome')({
  beforeLoad: async () => {
    const profile = await getProfile()
    if (!profile) throw redirect({ href: '/api/auth/sign-in?returnPathname=/welcome' })
    if (profile.organizationId) throw redirect({ to: '/' })
    return { profile }
  },
  loader: ({ context }) => context.profile,
  component: Welcome,
})

function Welcome() {
  const profile = Route.useLoaderData()
  const [name, setName] = useState('')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)

  const create = async () => {
    const trimmed = name.trim()
    if (!trimmed || busy) return
    setBusy(true)
    setError(null)
    try {
      await createOrganization({ data: { name: trimmed } })
      /* A full load rather than a client navigation: the session cookie
         changed, and the guard above has to read the new one.

         Into `/start` rather than the overview, because an overview of an
         organisation with nothing in it is a page of empty panels. The wizard
         sends itself away once there is a workflow. */
      window.location.href = '/start'
    } catch (e) {
      setBusy(false)
      setError(e instanceof Error ? e.message : String(e))
    }
  }

  return (
    <div className="max-w-xl mx-auto py-10 md:py-16 px-5">
      <p className="app-label text-copper pb-4 border-b border-copper-deep">
        {m.welcome_eyebrow()}
      </p>

      <h1 className="app-title text-bone mt-7">{m.welcome_title()}</h1>
      <p className="text-bone-dim mt-3 max-w-[60ch]">{m.welcome_lede()}</p>
      <p className="app-micro text-bone-faint mt-2">{profile.email}</p>

      <form
        className="mt-8"
        onSubmit={(e) => {
          e.preventDefault()
          void create()
        }}
      >
        <label className="app-label text-bone-faint block" htmlFor="org-name">
          {m.welcome_name_label()}
        </label>
        <input
          id="org-name"
          value={name}
          onChange={(e) => setName(e.target.value)}
          maxLength={120}
          autoComplete="organization"
          // biome-ignore lint/a11y/noAutofocus: the page has one field and exists to be filled in
          autoFocus
          placeholder={m.welcome_name_placeholder()}
          className="w-full mt-2 bg-ink-deep border border-rule focus:border-copper outline-none px-3 py-2.5 text-bone"
        />
        <p className="app-micro text-bone-faint mt-2">{m.welcome_name_hint()}</p>

        {error && <p className="app-micro text-vermillion mt-4">{error}</p>}

        <Btn type="submit" variant="primary" disabled={!name.trim() || busy} className="mt-6">
          {busy ? m.welcome_creating() : m.welcome_create()}
        </Btn>
      </form>
    </div>
  )
}
