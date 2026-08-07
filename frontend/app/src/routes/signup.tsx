import { createFileRoute } from '@tanstack/react-router'
import { useState } from 'react'
import { Btn } from '#/components/ui'
import { m } from '#/paraglide/messages'
import { getLocale } from '#/paraglide/runtime'

/* The terms have a version. Bump it when the terms change materially, so an
   existing acceptance stops counting and the user is asked again. */
const TERMS_VERSION = '2026-07-28'

export const Route = createFileRoute('/signup')({
  component: SignUp,
})

function SignUp() {
  const locale = getLocale()
  const site = locale === 'es' ? 'https://trazium.ai/es' : 'https://trazium.ai'
  const [accepted, setAccepted] = useState(false)

  const proceed = () => {
    if (!accepted) return
    /* Recorded client-side so the redirect route can check it. This is a gate,
       not the record: the authoritative acceptance — actor, version and
       timestamp — is written as an event once the account exists. */
    const payload = encodeURIComponent(
      JSON.stringify({ version: TERMS_VERSION, at: new Date().toISOString() }),
    )
    // biome-ignore lint/suspicious/noDocumentCookie: cookieStore is Chromium-only; this is a 30-minute client gate, not the record
    document.cookie = `trz_terms=${payload}; path=/; max-age=1800; samesite=lax`
    window.location.href = '/api/auth/sign-up'
  }

  return (
    <div className="max-w-xl mx-auto py-10 md:py-16">
      <p className="app-label text-copper pb-4 border-b border-copper-deep">{m.signup_eyebrow()}</p>

      <h1 className="app-title text-bone mt-7">{m.signup_title()}</h1>
      <p className="text-bone-dim mt-3 max-w-[60ch]">{m.signup_lede()}</p>

      <label className="flex items-start gap-3 mt-8 cursor-pointer">
        <input
          type="checkbox"
          checked={accepted}
          onChange={(e) => setAccepted(e.target.checked)}
          className="size-[18px] accent-copper mt-0.5 shrink-0"
        />
        <span className="text-bone-dim">
          {m.signup_accept_prefix()}{' '}
          <a
            href={`${site}/terms`}
            target="_blank"
            rel="noopener"
            className="text-copper border-b border-copper-deep hover:border-copper"
          >
            {m.signup_terms()}
          </a>{' '}
          {m.signup_and()}{' '}
          <a
            href={`${site}/privacy`}
            target="_blank"
            rel="noopener"
            className="text-copper border-b border-copper-deep hover:border-copper"
          >
            {m.signup_privacy()}
          </a>
          .
        </span>
      </label>

      <p className="app-micro text-bone-faint mt-3 max-w-[58ch]">
        {m.signup_version({ version: TERMS_VERSION })}
      </p>

      <div className="flex flex-wrap gap-3 mt-8">
        <Btn variant="primary" disabled={!accepted} onClick={proceed}>
          {m.signup_continue()}
        </Btn>
        <a
          href="/api/auth/sign-in"
          className="app-label self-center text-bone-dim hover:text-copper transition-colors px-2"
        >
          {m.signup_have_account()}
        </a>
      </div>

      <p className="app-micro text-bone-faint mt-10 border-l border-copper-deep pl-4 max-w-[62ch]">
        {m.signup_record_note()}
      </p>
    </div>
  )
}
