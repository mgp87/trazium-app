/* The session, and the organisations it can reach.

   Two things live here that live nowhere else. The person — their name, their
   email, their picture — comes from WorkOS and not from our database: WorkOS is
   where they change it, and a copy we render from would be a copy that goes
   stale. And the set of organisations they belong to, which is a WorkOS
   membership question rather than one our schema can answer, because a tenant
   only exists here once somebody has signed into it.

   Everything runs on the server. The access token is a bearer credential for
   the whole API and never crosses to the browser — the same rule `http.ts`
   follows, for the same reason. */

import { createServerFn } from '@tanstack/react-start'
import { getAuth, switchToOrganization } from '@workos/authkit-tanstack-react-start'
import { WorkOS } from '@workos-inc/node'
import { z } from 'zod'

/** Who is signed in, in the shape a screen needs. Never the token. */
export interface Profile {
  /** The WorkOS user id. Our own id for the same person is in `/v1/me`. */
  id: string
  email: string
  name: string
  avatarUrl: string | null
  joinedAt: string
  /** The organisation this session is scoped to, or null before one is chosen. */
  organizationId: string | null
}

export const getProfile = createServerFn({ method: 'GET' }).handler(
  async (): Promise<Profile | null> => {
    const auth = await getAuth()
    if (!auth.user) return null

    const { user } = auth
    const name = [user.firstName, user.lastName].filter(Boolean).join(' ')
    return {
      id: user.id,
      email: user.email,
      /* A person who has not filled in a name is shown their email rather than
         an empty header. */
      name: name || user.email,
      avatarUrl: user.profilePictureUrl ?? null,
      joinedAt: user.createdAt,
      organizationId: auth.organizationId ?? null,
    }
  },
)

/* The API key, not the client-side one: this reaches WorkOS as the
   application, which is why none of it can run in a browser. */
function workos() {
  const key = process.env.WORKOS_API_KEY
  if (!key) throw new Error('WORKOS_API_KEY is not set')
  return new WorkOS(key)
}

export interface Membership {
  id: string
  name: string
  /** What this person may do in it, as WorkOS records it. */
  role: string
}

/**
 * The organisations this person belongs to.
 *
 * WorkOS answers this, not our schema: a tenant exists here only once somebody
 * has signed into it, so an organisation somebody was just invited to would be
 * invisible to a query against `orgs` — which is exactly the one they need to
 * switch into.
 */
export const listMemberships = createServerFn({ method: 'GET' }).handler(
  async (): Promise<Membership[]> => {
    const auth = await getAuth()
    if (!auth.user) return []

    const client = workos()
    const { data } = await client.userManagement.listOrganizationMemberships({
      userId: auth.user.id,
      statuses: ['active'],
    })

    /* One call per organisation for its name. The list is a handful for any
       real person, and a name cached here would be a name that goes stale in
       the one place people look to tell two tenants apart. */
    const orgs = await Promise.all(
      data.map(async (membership) => {
        const org = await client.organizations.getOrganization(membership.organizationId)
        return {
          id: org.id,
          name: org.name,
          role: membership.role?.slug ?? 'member',
        }
      }),
    )
    return orgs
  },
)

/**
 * Move this session into another organisation.
 *
 * The session's organisation is what the API reads to decide the tenant, so
 * this is the only thing that changes what a person sees — there is no
 * client-side "current org" to keep in step with it, and no request that can
 * ask for one tenant while holding another's token.
 */
export const switchOrganization = createServerFn({ method: 'POST' })
  .inputValidator(z.object({ organizationId: z.string().min(1) }))
  .handler(async ({ data }) => {
    await switchToOrganization({ data: { organizationId: data.organizationId } })
    return { organizationId: data.organizationId }
  })

/**
 * The first organisation, for somebody who has just signed up.
 *
 * A person with no organisation can reach nothing: every table is behind a
 * tenant, and until one exists there is no tenant to be behind. So this is the
 * one thing they can do — and the moment it exists, the session switches into
 * it and the API's first request creates the tenant row and makes them its
 * owner (migration 0011).
 */
export const createOrganization = createServerFn({ method: 'POST' })
  .inputValidator(z.object({ name: z.string().trim().min(1).max(120) }))
  .handler(async ({ data }) => {
    const auth = await getAuth()
    if (!auth.user) throw new Error('not signed in')

    const client = workos()
    const org = await client.organizations.createOrganization({ name: data.name })
    await client.userManagement.createOrganizationMembership({
      userId: auth.user.id,
      organizationId: org.id,
    })

    /* Straight into it: an organisation somebody just made and then has to
       choose from a list is a step that exists only because the code was
       written that way. */
    await switchToOrganization({ data: { organizationId: org.id } })
    return { organizationId: org.id, name: org.name }
  })

/**
 * Invite somebody into this organisation.
 *
 * The invitation is WorkOS's, not ours. A person has to exist as an identity
 * before they can be a member of anything, and an email we sent ourselves
 * would produce somebody who signs in belonging to nothing — landing on
 * `/welcome` and making a second organisation, which is the opposite of being
 * invited into this one.
 *
 * The role travels with the invitation and arrives as a claim on their first
 * session, which is what `app_principal_from_workos` reads to write their
 * membership row (0011). A role WorkOS does not know becomes the least
 * privileged one, and an owner can change it afterwards.
 */
export const inviteToOrganization = createServerFn({ method: 'POST' })
  .inputValidator(
    z.object({
      email: z.string().trim().email(),
      role: z.enum(['admin', 'developer', 'auditor']),
    }),
  )
  .handler(async ({ data }) => {
    const auth = await getAuth()
    if (!auth.user || !auth.organizationId) throw new Error('not in an organisation')

    const invitation = await workos().userManagement.sendInvitation({
      email: data.email,
      organizationId: auth.organizationId,
      roleSlug: data.role,
      /* Who invited them, so the mail says so and the membership can be traced
         back to a person rather than to the application. */
      inviterUserId: auth.user.id,
    })
    return { id: invitation.id, email: invitation.email, state: invitation.state }
  })

/** Invitations sent and not yet accepted. */
export const listInvitations = createServerFn({ method: 'GET' }).handler(async () => {
  const auth = await getAuth()
  if (!auth.user || !auth.organizationId) return []

  const { data } = await workos().userManagement.listInvitations({
    organizationId: auth.organizationId,
  })
  return data
    .filter((invitation) => invitation.state === 'pending')
    .map((invitation) => ({
      id: invitation.id,
      email: invitation.email,
      expiresAt: invitation.expiresAt,
    }))
})

/** Withdraw one that has not been accepted. */
export const revokeInvitation = createServerFn({ method: 'POST' })
  .inputValidator(z.object({ id: z.string().min(1) }))
  .handler(async ({ data }) => {
    await workos().userManagement.revokeInvitation(data.id)
    return { revoked: data.id }
  })
