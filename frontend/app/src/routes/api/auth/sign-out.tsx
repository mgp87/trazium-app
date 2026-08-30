import { createFileRoute } from '@tanstack/react-router'
import { signOut } from '@workos/authkit-tanstack-react-start'

/* Signing out ends the session at WorkOS, not only here: a cookie dropped
   locally while the identity provider still holds a live session is a sign-out
   that puts somebody straight back in on the next visit.

   `signOut` clears the cookie and answers with the redirect itself, which is
   why this handler has nothing left to return. */
export const Route = createFileRoute('/api/auth/sign-out')({
  server: {
    handlers: {
      GET: async () => {
        await signOut({ data: { returnTo: '/' } })
        return new Response(null, { status: 307, headers: { Location: '/' } })
      },
    },
  },
})
