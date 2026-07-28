import { createFileRoute } from '@tanstack/react-router'
import { Plus } from 'lucide-react'
import { listMembers } from '#/lib/api/client'
import { Btn, PageHeader, Stamp, Table, Td, Th } from '#/components/ui'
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
  const locale = getLocale()

  return (
    <>
      <PageHeader
        title={m.members_title()}
        subtitle={m.members_subtitle()}
        actions={
          <Btn variant="primary" size="sm">
            <Plus className="size-3.5" />
            {m.members_invite()}
          </Btn>
        }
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
