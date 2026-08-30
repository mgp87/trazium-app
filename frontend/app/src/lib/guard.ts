/* What a signed-out browser may see.

   The API authorises every request for itself — tenant by RLS, permission by
   role or scope — so this adds no authority. It decides what a browser is
   shown, and sends somebody who is not signed in to sign in rather than to a
   screen that would fail one request at a time.

   An allow-list rather than a deny-list: a route added tomorrow is protected
   because nobody remembered to protect it, which is the only way this stays
   true as the app grows. */

const PUBLIC = [
  // Signing up, and naming a first organisation.
  '/signup',
  '/welcome',
  // The auth handshake itself, which does its own checking.
  '/api/auth',
  // A leaked page here is a page anybody can read. Its self-check walks the
  // generated route tree, so a screen added tomorrow is checked tomorrow.
]

/** Whether this path is reachable without a session. */
export function isPublic(pathname: string): boolean {
  /* Locale-prefixed paths are the same routes: `/es/signup` is `/signup`, and
     a guard that did not know it would bounce a Spanish speaker off the page
     that exists for people with no session at all. */
  const path = pathname.replace(/^\/[a-z]{2}(?=\/|$)/, '') || '/'
  /* On a segment boundary, not on characters: `/signups-report` starts with
     `/signup` and is not it. */
  return PUBLIC.some((allowed) => path === allowed || path.startsWith(`${allowed}/`))
}
