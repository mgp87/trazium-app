import { useState } from 'react'
import { createFileRoute, useRouter } from '@tanstack/react-router'
import { Plus } from 'lucide-react'
import { inviteMember, listMembers } from '#/lib/api/client'
import { Btn, Field, Input, Modal, PageHeader, Select, Stamp, Table, Td, Th } from '#/components/ui'
import { relative } from '#/lib/format'
import { m } from '#/paraglide/messages'
import { getLocale } from '#/paraglide/runtime'
import type { Role } from '#/lib/api/types'

const ROLE_LABEL: Record<Role, () => string> = {
  owner: m.role_owner,
  admin: m.role_admin,
  developer: m.role_developer,
  auditor: m.role_auditor,
}

export const Route = createFileRoute('/members')({
  loader: async () => ({ members: await listMembers() }),
  component: Members,
})

function Members() {
  const { members } = Route.useLoaderData()
  const router = useRouter()
  const locale = getLocale()
  const [inviteOpen, setInviteOpen] = useState(false)

  return (
    <>
      <PageHeader
        title={m.members_title()}
        subtitle={m.members_subtitle()}
        actions={
          <Btn variant="primary" size="sm" onClick={() => setInviteOpen(true)}>
            <Plus className="size-3.5" />
            {m.members_invite()}
          </Btn>
        }
      />

      <InviteDialog
        open={inviteOpen}
        onClose={() => setInviteOpen(false)}
        onInvited={() => router.invalidate()}
      />

      <Table>
        <thead>
          <tr>
            <Th>{m.members_title()}</Th>
            <Th>{m.members_role()}</Th>
            <Th>{m.members_status()}</Th>
            <Th className="text-right">{m.members_lastactive()}</Th>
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
                <Stamp tone={member.role === 'auditor' ? 'neutral' : 'wait'}>
                  {ROLE_LABEL[member.role]()}
                </Stamp>
              </Td>
              <Td>
                <span
                  className={
                    member.status === 'active' ? 'text-verdigris' : 'text-bone-faint'
                  }
                >
                  {member.status === 'active'
                    ? m.members_status_active()
                    : m.members_status_invited()}
                </span>
              </Td>
              <Td className="text-right text-bone-faint">
                {relative(member.lastActive, locale)}
              </Td>
            </tr>
          ))}
        </tbody>
      </Table>
    </>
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
  const [name, setName] = useState('')
  const [email, setEmail] = useState('')
  const [role, setRole] = useState<Role>('developer')
  const [error, setError] = useState<string | null>(null)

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
            disabled={!name.trim() || !email.includes('@')}
            onClick={async () => {
              try {
                await inviteMember({ name: name.trim(), email: email.trim(), role })
                onInvited()
                onClose()
                setName('')
                setEmail('')
                setError(null)
              } catch (e) {
                setError(e instanceof Error ? e.message : String(e))
              }
            }}
          >
            {m.members_invite()}
          </Btn>
        </>
      }
    >
      <Field label={m.common_name()}>
        <Input value={name} onChange={(e) => setName(e.target.value)} />
      </Field>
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
          onChange={(e) => setRole(e.target.value as Role)}
          className="w-full normal-case tracking-normal"
        >
          {(Object.keys(ROLE_LABEL) as Role[]).map((r) => (
            <option key={r} value={r}>
              {ROLE_LABEL[r]()}
            </option>
          ))}
        </Select>
      </Field>
    </Modal>
  )
}
