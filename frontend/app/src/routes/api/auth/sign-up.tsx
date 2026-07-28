import { createFileRoute } from '@tanstack/react-router'
import { getSignUpUrl } from '@workos/authkit-tanstack-react-start'

/* Sign-up is gated by /signup, which will not link here until the terms are
   accepted. The acceptance is recorded in a cookie by that page and read back
   here, so the redirect cannot be reached by typing the URL. */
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

        const url = await getSignUpUrl()
        return new Response(null, {
          status: 307,
          headers: { Location: url },
        })
      },
    },
  },
})
