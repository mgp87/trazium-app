import { createFileRoute } from '@tanstack/react-router'
import { useEffect, useState } from 'react'
import { Btn } from '#/components/ui'
import { m } from '#/paraglide/messages'
import { getLocale } from '#/paraglide/runtime'

/* The terms have a version. Bump it when the terms change materially, so an
   existing acceptance stops counting and the user is asked again. */
const TERMS_VERSION = '2026-07-28'

export const Route = createFileRoute('/signup')({
  /* Whether this deployment challenges at all, and with which key. The secret
     half never leaves the server; the site key is public by design. */
  loader: () => ({
    siteKey: process.env.TURNSTILE_SITE_KEY ?? null,
  }),
  component: SignUp,
})

function SignUp() {
  const { siteKey } = Route.useLoaderData()
  const locale = getLocale()
  const site = locale === 'es' ? 'https://trazium.ai/es' : 'https://trazium.ai'
  const [accepted, setAccepted] = useState(false)
  const [solved, setSolved] = useState<string | null>(null)

  /* The widget, loaded only where a key says to. A deployment with no key —
     a laptop, a preview — has no challenge and no script from Cloudflare. */
  useEffect(() => {
    if (!siteKey) return
    const script = document.createElement('script')
    script.src = 'https://challenges.cloudflare.com/turnstile/v0/api.js'
    script.async = true
    document.head.append(script)
    return () => script.remove()
  }, [siteKey])

  useEffect(() => {
    if (!siteKey)
      return /* The widget writes its token into a hidden input; the callback is what
       the global script calls, and it has to exist before the script runs. */
    ;(window as unknown as { onTurnstile?: (token: string) => void }).onTurnstile = setSolved
  }, [siteKey])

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

    /* The challenge's answer travels the same way and for the same reason: the
       next hop is a redirect, and a redirect carries no body. Short-lived,
       because a Turnstile token is single-use and expires on its own. */
    if (solved) {
      // biome-ignore lint/suspicious/noDocumentCookie: cookieStore is Chromium-only; this is a one-hop carrier, not the record
      document.cookie = `trz_turnstile=${encodeURIComponent(solved)}; path=/; max-age=300; samesite=lax`
    }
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

      {/* Only where a key configured one. The widget solves itself for most
          people and asks nothing; it exists for the traffic that is not
          people. */}
      {siteKey && (
        <div
          className="cf-turnstile mt-6"
          data-sitekey={siteKey}
          data-callback="onTurnstile"
          data-theme="dark"
        />
      )}

      <div className="flex flex-wrap gap-3 mt-8">
        <Btn
          variant="primary"
          disabled={!accepted || (Boolean(siteKey) && !solved)}
          onClick={proceed}
        >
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
