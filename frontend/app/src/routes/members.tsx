import { createFileRoute, useRouter } from '@tanstack/react-router'
import { Plus, X } from 'lucide-react'
import { useState } from 'react'
import {
  Btn,
  Field,
  Input,
  Modal,
  PageHeader,
  Panel,
  Select,
  Stamp,
  Table,
  Td,
  Th,
} from '#/components/ui'
import {
  cancelInvitation,
  getViewer,
  inviteMember,
  listMembers,
  listPendingInvitations,
  removeMember,
  setMemberRole,
} from '#/lib/api/client'
import type { Member, Role } from '#/lib/api/types'
import { absolute, relative } from '#/lib/format'
import { m } from '#/paraglide/messages'
import { getLocale } from '#/paraglide/runtime'

const ROLE_LABEL: Record<Role, () => string> = {
  owner: m.role_owner,
  admin: m.role_admin,
  developer: m.role_developer,
  auditor: m.role_auditor,
}

/* Ownership is not granted by invitation. An organisation gets its first owner
   by whoever created it, and every one after that is granted deliberately by an
   owner already in it — an invitation link that conferred ownership would be
   ownership handed to whoever opens an email. */
const INVITABLE = ['admin', 'developer', 'auditor'] as const

export const Route = createFileRoute('/members')({
  loader: async () => ({
    members: await listMembers(),
    invitations: await listPendingInvitations(),
    viewer: await getViewer(),
  }),
  component: Members,
})

function Members() {
  const { members, invitations, viewer } = Route.useLoaderData()
  const router = useRouter()
  const locale = getLocale()
  const [inviteOpen, setInviteOpen] = useState(false)
  const [error, setError] = useState<string | null>(null)

  /* What this person may do here, decided by the API and shown honestly: an
     auditor sees the roster and no controls, rather than controls that fail. */
  const mayAdminister = viewer.role === 'owner' || viewer.role === 'admin'

  /* The refusals are the API's — an organisation always has an owner, and only
     an owner grants ownership — so they arrive as sentences worth showing
     rather than as errors to swallow. */
  const attempt = async (change: () => Promise<unknown>) => {
    setError(null)
    try {
      await change()
      await router.invalidate()
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    }
  }

  return (
    <>
      <PageHeader
        title={m.members_title()}
        subtitle={m.members_subtitle()}
        actions={
          mayAdminister && (
            <Btn variant="primary" size="sm" onClick={() => setInviteOpen(true)}>
              <Plus className="size-3.5" />
              {m.members_invite()}
            </Btn>
          )
        }
      />

      <InviteDialog
        open={inviteOpen}
        onClose={() => setInviteOpen(false)}
        onInvited={() => router.invalidate()}
      />

      {error && (
        <p className="app-data border-l-2 border-vermillion bg-vermillion/8 text-vermillion px-4 py-3 mb-6">
          {error}
        </p>
      )}

      <Table>
        <thead>
          <tr>
            <Th>{m.members_title()}</Th>
            <Th>{m.members_role()}</Th>
            <Th>{m.members_status()}</Th>
            <Th className="text-right">{m.members_lastactive()}</Th>
            {mayAdminister && <Th className="text-right sr-only">{m.common_actions()}</Th>}
          </tr>
        </thead>
        <tbody>
          {members.map((member) => (
            <tr key={member.id} className="transition-colors hover:bg-copper/5">
              <Td className="whitespace-normal">
                <span className="text-bone font-sans">{member.name}</span>
                <span className="block app-micro text-bone-faint mt-0.5">{member.email}</span>
              </Td>
              <Td>
                {mayAdminister ? (
                  <RolePicker
                    member={member}
                    onChange={(role) => attempt(() => setMemberRole(member.id, role))}
                  />
                ) : (
                  <Stamp tone={member.role === 'auditor' ? 'neutral' : 'wait'}>
                    {ROLE_LABEL[member.role]()}
                  </Stamp>
                )}
              </Td>
              <Td>
                <span className={member.status === 'active' ? 'text-verdigris' : 'text-bone-faint'}>
                  {member.status === 'active'
                    ? m.members_status_active()
                    : m.members_status_invited()}
                </span>
              </Td>
              <Td className="text-right text-bone-faint">
                {/* Null until they have signed in once, which is not the same
                    as having been idle since the epoch. */}
                {member.lastActive ? relative(member.lastActive, locale) : '—'}
              </Td>
              {mayAdminister && (
                <Td className="text-right">
                  {/* Not yourself: a person who could remove their own
                      membership could lock themselves out of an organisation
                      they still own. */}
                  {member.id !== viewer.id && (
                    <button
                      type="button"
                      onClick={() => attempt(() => removeMember(member.id))}
                      aria-label={m.members_remove()}
                      className="app-micro text-bone-faint hover:text-vermillion transition-colors"
                    >
                      {m.members_remove()}
                    </button>
                  )}
                </Td>
              )}
            </tr>
          ))}
        </tbody>
      </Table>

      {/* ------------------------------------------------- invitations sent */}
      {invitations.length > 0 && (
        <Panel
          label={m.members_pending()}
          meta={String(invitations.length)}
          className="mt-8"
          bodyClassName="p-0"
        >
          <ul>
            {invitations.map((invitation) => (
              <li
                key={invitation.id}
                className="flex items-baseline gap-4 px-4 py-3 border-b border-rule last:border-b-0"
              >
                <span className="text-bone min-w-0 truncate">{invitation.email}</span>
                <span className="app-micro text-bone-faint ml-auto shrink-0">
                  {m.members_expires({ when: absolute(invitation.expiresAt, locale) })}
                </span>
                {mayAdminister && (
                  <button
                    type="button"
                    onClick={() => attempt(() => cancelInvitation(invitation.id))}
                    aria-label={m.members_revoke()}
                    className="text-bone-faint hover:text-vermillion transition-colors shrink-0"
                  >
                    <X className="size-3.5" />
                  </button>
                )}
              </li>
            ))}
          </ul>
        </Panel>
      )}
    </>
  )
}

function RolePicker({ member, onChange }: { member: Member; onChange: (role: Role) => void }) {
  return (
    <Select
      value={member.role}
      onChange={(e) => onChange(e.target.value as Role)}
      aria-label={m.members_role()}
      className="normal-case tracking-normal"
    >
      {(Object.keys(ROLE_LABEL) as Role[]).map((role) => (
        <option key={role} value={role}>
          {ROLE_LABEL[role]()}
        </option>
      ))}
    </Select>
  )
}

function InviteDialog({
  open,
  onClose,
  onInvited,
}: {
  open: boolean
  onClose: () => void
  onInvited: () => void
}) {
  const [email, setEmail] = useState('')
  const [role, setRole] = useState<(typeof INVITABLE)[number]>('developer')
  const [error, setError] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)

  const send = async () => {
    setBusy(true)
    try {
      await inviteMember({ email: email.trim(), role })
      onInvited()
      onClose()
      setEmail('')
      setError(null)
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setBusy(false)
    }
  }

  return (
    <Modal
      open={open}
      onClose={onClose}
      title={m.members_invite()}
      description={m.members_invite_hint()}
      footer={
        <>
          <Btn size="sm" variant="quiet" onClick={onClose}>
            {m.common_cancel()}
          </Btn>
          <Btn
            size="sm"
            variant="primary"
            disabled={!email.includes('@') || busy}
            onClick={() => void send()}
          >
            {m.members_invite()}
          </Btn>
        </>
      }
    >
      {/* No name field: the invitation carries an address and a role, and the
          person tells us their own name when they accept it. Anything we typed
          for them would be a guess we then showed back to them. */}
      <Field label={m.members_email()} error={error ?? undefined}>
        <Input
          type="email"
          value={email}
          onChange={(e) => setEmail(e.target.value)}
          spellCheck={false}
        />
      </Field>
      <Field label={m.members_role()}>
        <Select
          value={role}
          onChange={(e) => setRole(e.target.value as (typeof INVITABLE)[number])}
          className="w-full normal-case tracking-normal"
        >
          {INVITABLE.map((r) => (
            <option key={r} value={r}>
              {ROLE_LABEL[r]()}
            </option>
          ))}
        </Select>
      </Field>
    </Modal>
  )
}
