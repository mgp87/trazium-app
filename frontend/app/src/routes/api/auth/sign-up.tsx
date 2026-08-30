import { createFileRoute } from '@tanstack/react-router'
import { getSignUpUrl } from '@workos/authkit-tanstack-react-start'
import { verify } from '#/lib/turnstile'

/* Sign-up is gated by /signup, which will not link here until the terms are
   accepted. The acceptance is recorded in a cookie by that page and read back
   here, so the redirect cannot be reached by typing the URL.

   And by Turnstile, where a deployment has configured one: this is the single
   door a stranger can make do work — an identity, an organisation, a tenant, a
   chain — and a script that finds it will make thousands, under our sending
   domain. Without a secret configured the check passes, which is what a
   laptop needs and what production must not be left as. */
export const Route = createFileRoute('/api/auth/sign-up')({
  server: {
    handlers: {
      GET: async ({ request }) => {
        const cookie = request.headers.get('cookie') ?? ''
        const accepted = /(?:^|;\s*)trz_terms=([^;]+)/.exec(cookie)?.[1]

        if (!accepted) {
          return new Response(null, {
            status: 307,
            headers: { Location: '/signup' },
          })
        }

        /* The token the widget produced, carried on the same cookie hop as the
           acceptance. Back to /signup on failure rather than an error page: a
           person who genuinely failed a challenge should see the form again,
           and a script learns nothing from either answer. */
        const human = /(?:^|;\s*)trz_turnstile=([^;]+)/.exec(cookie)?.[1]
        const passed = await verify(
          human ? decodeURIComponent(human) : null,
          request.headers.get('cf-connecting-ip') ?? undefined,
        )
        if (!passed) {
          return new Response(null, {
            status: 307,
            headers: { Location: '/signup?challenge=1' },
          })
        }

        const url = await getSignUpUrl()
        return new Response(null, {
          status: 307,
          headers: { Location: url },
        })
      },
    },
  },
})
