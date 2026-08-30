/* The signup door, and who is allowed to knock on it.

   Sign-up is the one place a stranger can make this system do work: create a
   WorkOS identity, and with it an organisation, a tenant row, environments and
   a chain. A script that finds it will make thousands, and the cost of that is
   not ours alone — the mail goes out under our domain, and a sender that mails
   strangers all night stops being deliverable for the customers who wanted it.

   Turnstile is the check, and it is deliberately optional. Without a secret
   configured the door is open, which is what a developer running this locally
   needs and what a deployment must not do — so `configured()` is exported and
   the deployment checklist asks about it, rather than a silent default that
   nobody notices either way. */

/** Whether this deployment enforces the check at all. */
export function configured(): boolean {
  return Boolean(process.env.TURNSTILE_SECRET_KEY)
}

/**
 * Verify a Turnstile token with Cloudflare.
 *
 * Fails closed: a network error talking to Cloudflare means we do not know
 * whether this was a person, and "we do not know" is not a reason to let a
 * signup through on a door that exists precisely for the case where we cannot
 * tell.
 */
export async function verify(token: string | null, ip?: string): Promise<boolean> {
  const secret = process.env.TURNSTILE_SECRET_KEY
  if (!secret) return true
  if (!token) return false

  const body = new URLSearchParams({ secret, response: token })
  if (ip) body.set('remoteip', ip)

  try {
    const res = await fetch('https://challenges.cloudflare.com/turnstile/v0/siteverify', {
      method: 'POST',
      body,
      /* A door that hangs is a door that is closed to everybody. Cloudflare
         answers in tens of milliseconds; five seconds is already an outage. */
      signal: AbortSignal.timeout(5_000),
    })
    const verdict = (await res.json()) as { success?: boolean }
    return verdict.success === true
  } catch {
    return false
  }
}
