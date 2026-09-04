import { createFileRoute, useRouter } from '@tanstack/react-router'
import { useState } from 'react'
import { Btn, Field, Input, PageHeader, Select, Table, Td, Th } from '#/components/ui'
import {
  getOrg,
  getPermissions,
  listMembers,
  listProjects,
  renameOrg,
  setMemberRole,
} from '#/lib/api/client'
import type { Org, Role } from '#/lib/api/types'
import { relative } from '#/lib/format'
import { m } from '#/paraglide/messages'
import { getLocale } from '#/paraglide/runtime'

const ROLES: Role[] = ['owner', 'admin', 'developer', 'auditor']

const ROLE_LABEL: Record<Role, () => string> = {
  owner: m.role_owner,
  admin: m.role_admin,
  developer: m.role_developer,
  auditor: m.role_auditor,
}

/* The label for a row the server sent. Keyed by string rather than by
   `Capability`, so a capability added on the server renders as its own name
   instead of failing to render — the table's job is to tell the truth about
   the rules, and a missing translation is not a reason to hide one. */
const CAP_LABEL: Record<string, () => string> = {
  'workflow.read': m.cap_workflow_read,
  'workflow.write': m.cap_workflow_write,
  'definition.push': m.cap_definition_push,
  'env.promote': m.cap_env_promote,
  'env.promote_protected': m.cap_env_promote_protected,
  'secret.write': m.cap_secret_write,
  'run.cancel': m.cap_run_cancel,
  'approval.decide': m.cap_approval_decide,
  'member.manage': m.cap_member_manage,
  'token.manage': m.cap_token_manage,
  'project.manage': m.cap_project_manage,
}

export const Route = createFileRoute('/admin')({
  loader: async () => ({
    org: await getOrg(),
    members: await listMembers(),
    projects: await listProjects(),
    permissions: await getPermissions(),
  }),
  component: Admin,
})

function Admin() {
  const { org, members, projects, permissions } = Route.useLoaderData()
  const router = useRouter()
  const locale = getLocale()

  const projectsFor = (memberId: string) =>
    projects.filter((p) => p.members.some((g) => g.memberId === memberId))

  return (
    <>
      <PageHeader title={m.nav_setup()} subtitle={m.admin_subtitle()} />

      {/* -------------------------------------------------- organisation */}
      <section className="mb-12">
        <h2 className="app-label text-bone-faint pb-3 border-b border-copper-deep mb-4">
          {m.admin_organisation()}
        </h2>
        <OrgName org={org} onRenamed={() => router.invalidate()} />
      </section>

      {/* -------------------------------------------------------- people */}
      <section className="mb-12">
        <h2 className="app-label text-bone-faint pb-3 border-b border-copper-deep mb-1">
          {m.admin_people()}
        </h2>

        <Table>
          <thead>
            <tr>
              <Th>{m.members_title()}</Th>
              <Th>{m.members_role()}</Th>
              <Th>{m.projects_title()}</Th>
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
                  <Select
                    value={member.role}
                    aria-label={m.admin_change_role()}
                    onChange={async (e) => {
                      await setMemberRole(member.id, e.target.value as Role)
                      router.invalidate()
                    }}
                  >
                    {ROLES.map((role) => (
                      <option key={role} value={role}>
                        {ROLE_LABEL[role]()}
                      </option>
                    ))}
                  </Select>
                </Td>
                <Td className="whitespace-normal max-w-[280px]">
                  {projectsFor(member.id).length === 0 ? (
                    <span className="app-micro text-bone-faint">{m.common_none()}</span>
                  ) : (
                    <span className="flex flex-wrap gap-1.5">
                      {projectsFor(member.id).map((p) => (
                        <span
                          key={p.id}
                          className="app-micro text-bone-dim border border-rule px-1.5 py-0.5"
                        >
                          {p.name}
                        </span>
                      ))}
                    </span>
                  )}
                </Td>
                <Td>
                  <span
                    className={member.status === 'active' ? 'text-verdigris' : 'text-bone-faint'}
                  >
                    {member.status === 'active'
                      ? m.members_status_active()
                      : m.members_status_invited()}
                  </span>
                </Td>
                <Td className="text-right text-bone-faint">
                  {member.lastActive ? relative(member.lastActive, locale) : '—'}
                </Td>
              </tr>
            ))}
          </tbody>
        </Table>
      </section>

      {/* --------------------------------------------------- permissions */}
      <section>
        <h2 className="app-label text-bone-faint pb-3 border-b border-copper-deep mb-4">
          {m.admin_permissions()}
        </h2>
        <p className="text-bone-dim max-w-[76ch] mb-6">{m.admin_permissions_hint()}</p>

        <Table>
          <thead>
            <tr>
              <Th>{m.admin_capability()}</Th>
              <Th>{m.admin_scope()}</Th>
              {ROLES.map((role) => (
                <Th key={role} className="text-center">
                  {ROLE_LABEL[role]()}
                </Th>
              ))}
            </tr>
          </thead>
          <tbody>
            {permissions.map((rule) => (
              <tr key={rule.capability} className="transition-colors hover:bg-copper/5">
                <Td className="whitespace-normal">
                  <span className="text-bone font-sans">
                    {CAP_LABEL[rule.capability]?.() ?? rule.capability}
                  </span>
                  <span className="block app-micro text-bone-faint mt-0.5">
                    {rule.capability}
                    {rule.peopleOnly && ` · ${m.admin_people_only()}`}
                  </span>
                </Td>
                <Td className="text-bone-faint font-mono">{rule.scope}</Td>
                {ROLES.map((role) => (
                  <Td key={role} className="text-center">
                    {/* The glyph is decoration; a reader that cannot see the
                        column carries the sentence instead. */}
                    <span className="sr-only">
                      {`${ROLE_LABEL[role]()}: ${
                        rule.roles.includes(role) ? m.common_yes() : m.common_no()
                      }`}
                    </span>
                    <span
                      aria-hidden
                      className={rule.roles.includes(role) ? 'text-verdigris' : 'text-bone-faint'}
                    >
                      {rule.roles.includes(role) ? '✓' : '·'}
                    </span>
                  </Td>
                ))}
              </tr>
            ))}
          </tbody>
        </Table>
      </section>
    </>
  )
}

/* The organisation's name, and nothing else about it.

   An organisation's first name is the WorkOS id it was created under, because
   that is all anybody knew about it at the time. This is where somebody says
   what it is actually called — and the slug deliberately stays put, because it
   is in bookmarked URLs and in issued tokens. */
function OrgName({ org, onRenamed }: { org: Org; onRenamed: () => void }) {
  const [name, setName] = useState(org.name)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)

  const save = async () => {
    setBusy(true)
    setError(null)
    try {
      await renameOrg(name.trim())
      onRenamed()
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setBusy(false)
    }
  }

  return (
    <form
      className="flex flex-wrap items-end gap-4"
      onSubmit={(e) => {
        e.preventDefault()
        void save()
      }}
    >
      <div className="min-w-0 basis-72">
        <Field label={m.admin_org_name()} error={error ?? undefined}>
          <Input value={name} onChange={(e) => setName(e.target.value)} maxLength={120} />
        </Field>
      </div>
      <div className="min-w-0">
        <p className="app-label text-bone-faint">{m.admin_org_slug()}</p>
        <p className="app-data text-bone-dim mt-2">{org.slug}</p>
      </div>
      <div className="min-w-0">
        <p className="app-label text-bone-faint">{m.admin_org_plan()}</p>
        <p className="app-data text-bone-dim mt-2">{org.plan}</p>
      </div>
      <Btn
        type="submit"
        size="sm"
        variant="primary"
        disabled={busy || !name.trim() || name.trim() === org.name}
      >
        {m.common_save()}
      </Btn>
    </form>
  )
}
