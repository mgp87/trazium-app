import { useState } from 'react'
import { Link, createFileRoute, useRouter } from '@tanstack/react-router'
import { Camera, Trash2 } from 'lucide-react'
import {
  getPermissions,
  getViewer,
  listProjects,
  listRuns,
  listWorkflows,
  updateViewer,
} from '#/lib/api/client'
import { Avatar } from '#/components/avatar'
import { Btn, Hash, PageHeader, Panel, Stamp } from '#/components/ui'

import { readImageFile } from '#/lib/export'
import { absolute, bytes, relative } from '#/lib/format'
import { m } from '#/paraglide/messages'
import { getLocale } from '#/paraglide/runtime'
import type { Capability, Role } from '#/lib/api/types'

const ROLE_LABEL: Record<Role, () => string> = {
  owner: m.role_owner,
  admin: m.role_admin,
  developer: m.role_developer,
  auditor: m.role_auditor,
}

const CAP_LABEL: Record<Capability, () => string> = {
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

export const Route = createFileRoute('/profile')({
  loader: async () => {
    const viewer = await getViewer()
    return {
      viewer,
      projects: (await listProjects()).filter((p) =>
        p.members.some((g) => g.memberId === viewer.id),
      ),
      workflows: await listWorkflows(),
      permissions: await getPermissions(),
      runs: await listRuns(),
    }
  },
  component: Profile,
})

function Profile() {
  const { viewer, projects, workflows, permissions, runs } = Route.useLoaderData()
  const router = useRouter()
  const locale = getLocale()

  const nameOf = (slug: string) => workflows.find((w) => w.slug === slug)?.name ?? slug

  /* What this person may do is read off the same matrix the admin screen
     edits — never a second list that can drift from it. */
  const can = (Object.keys(CAP_LABEL) as Capability[]).filter((cap) =>
    (permissions[cap] ?? []).includes(viewer.role),
  )

  /* Runs the viewer's projects own. With no project, everything they can see. */
  const ownedSlugs = new Set(projects.flatMap((p) => p.workflows))
  const relevantRuns = (ownedSlugs.size > 0
    ? runs.filter((r) => ownedSlugs.has(r.workflow))
    : runs
  ).slice(0, 6)

  return (
    <>
      <PageHeader title={m.profile_title()} subtitle={m.profile_subtitle()} />

      <div className="flex flex-wrap items-start gap-6 border-y border-rule py-6 mb-10">
        <AvatarField
          name={viewer.name}
          src={viewer.avatarUrl}
          locale={locale}
          onChange={async (next) => {
            await updateViewer({ avatarUrl: next })
            router.invalidate()
          }}
        />

        <div className="min-w-0 flex-1 basis-64">
          <p className="app-title text-bone text-[1.375rem]">{viewer.name}</p>
          <p className="text-bone-dim mt-1.5">{viewer.email}</p>
          <p className="flex flex-wrap items-center gap-3 mt-4">
            <Stamp tone={viewer.role === 'auditor' ? 'neutral' : 'wait'}>
              {ROLE_LABEL[viewer.role]()}
            </Stamp>
            <span className="app-label text-bone-faint">{viewer.orgName}</span>
          </p>
        </div>
      </div>

      {/* ---------------------------------------------------------- facts */}
      <dl className="grid grid-cols-2 md:grid-cols-3 xl:grid-cols-6 gap-x-6 gap-y-8 mb-10">
        <Fact label={m.profile_member_number()}>
          <Hash value={viewer.memberNumber} />
        </Fact>
        <Fact label={m.profile_user_id()}>
          <Hash value={viewer.id} />
        </Fact>
        <Fact label={m.profile_organization()}>{viewer.orgName}</Fact>
        <Fact label={m.profile_timezone()}>{viewer.timezone}</Fact>
        <Fact label={m.profile_joined()}>{absolute(viewer.joinedAt, locale)}</Fact>
        <Fact label={m.members_lastactive()}>{relative(viewer.lastActive, locale)}</Fact>
      </dl>

      <div className="grid gap-6 lg:grid-cols-2 mb-10">
        {/* ------------------------------------------------------ projects */}
        <Panel label={m.projects_title()} meta={String(projects.length)} bodyClassName="p-0">
          {projects.length === 0 ? (
            <p className="text-bone-faint p-4">{m.profile_no_projects()}</p>
          ) : (
            <ul>
              {projects.map((project) => (
                <li key={project.id} className="border-b border-rule last:border-b-0 px-4 py-3">
                  <p className="flex flex-wrap items-baseline gap-3">
                    <Link
                      to="/projects"
                      className="text-copper hover:text-copper-bright transition-colors"
                    >
                      {project.name}
                    </Link>
                    <Stamp tone="neutral">
                      {ROLE_LABEL[
                        project.members.find((g) => g.memberId === viewer.id)?.role ?? viewer.role
                      ]()}
                    </Stamp>
                  </p>
                  <p className="app-micro text-bone-faint mt-1.5 truncate">
                    {project.workflows.map(nameOf).join(' · ') || m.common_none()}
                  </p>
                </li>
              ))}
            </ul>
          )}
        </Panel>

        {/* --------------------------------------------------- capabilities */}
        <Panel label={m.admin_permissions()} meta={String(can.length)}>
          <p className="app-micro text-bone-faint mb-4 max-w-[52ch]">
            {m.profile_capabilities_hint()}
          </p>
          <ul className="flex flex-wrap gap-2">
            {can.map((cap) => (
              <li
                key={cap}
                className="app-micro text-bone-dim border border-rule px-2 py-1 whitespace-nowrap"
              >
                {CAP_LABEL[cap]()}
              </li>
            ))}
          </ul>
        </Panel>
      </div>

      {/* ----------------------------------------------------------- runs */}
      <section>
        <div className="flex items-baseline justify-between gap-4 pb-3 border-b border-copper-deep mb-1">
          <h2 className="app-label text-bone-faint">{m.profile_recent()}</h2>
          <Link to="/runs" className="app-label text-copper hover:text-copper-bright">
            {m.overview_recent_all()}
          </Link>
        </div>
        <ul>
          {relevantRuns.map((run) => (
            <li key={run.id} className="border-b border-rule">
              <Link
                to="/runs/$runId"
                params={{ runId: run.id }}
                className="flex flex-wrap items-baseline gap-x-4 gap-y-1 px-1 py-3 hover:bg-copper/5 transition-colors"
              >
                <span className="app-data text-copper">{run.id.slice(0, 8)}</span>
                <span className="text-bone-dim truncate min-w-0 flex-1">{run.workflowName}</span>
                <span className="app-micro text-bone-faint">{run.env}</span>
                <span className="app-micro text-bone-faint">
                  {relative(run.startedAt, locale)}
                </span>
              </Link>
            </li>
          ))}
        </ul>
      </section>
    </>
  )
}

function Fact({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <div className="min-w-0">
      <dt className="app-label text-bone-faint">{label}</dt>
      <dd className="app-data text-bone mt-2 truncate">{children}</dd>
    </div>
  )
}

/* Changing the picture.

   The file never leaves the browser here: it is read to a data URL and handed
   to the same PATCH the rest of the profile uses. When there is a real API this
   becomes an upload and the field keeps its shape. The cap is deliberately
   small — an avatar renders at 80px, and a 5MB JPEG in a JSON body is somebody
   else's incident later. */
const MAX_AVATAR_BYTES = 512 * 1024

function AvatarField({
  name,
  src,
  locale,
  onChange,
}: {
  name: string
  src: string | null
  locale: string
  onChange: (next: string | null) => Promise<void>
}) {
  const [error, setError] = useState<string | null>(null)

  const pick = async () => {
    const picked = await readImageFile(MAX_AVATAR_BYTES)
    if (!picked) return
    if ('error' in picked) {
      return setError(
        m.profile_avatar_too_large({
          size: bytes(picked.bytes, locale),
          max: bytes(MAX_AVATAR_BYTES, locale),
        }),
      )
    }
    setError(null)
    await onChange(picked.dataUrl)
  }

  return (
    <div>
      <Avatar name={name} src={src} size="lg" />

      <div className="flex flex-wrap gap-2 mt-3">
        <Btn size="sm" variant="ghost" onClick={() => void pick()}>
          <Camera className="size-3.5" />
          {src ? m.profile_avatar_replace() : m.profile_avatar_add()}
        </Btn>
        {src && (
          <Btn size="sm" variant="quiet" onClick={() => void onChange(null)}>
            <Trash2 className="size-3.5" />
            {m.profile_avatar_remove()}
          </Btn>
        )}
      </div>

      {error ? (
        <p className="app-micro text-vermillion mt-2 max-w-[32ch]">{error}</p>
      ) : (
        <p className="app-micro text-bone-faint mt-2 max-w-[32ch]">
          {m.profile_avatar_hint({ max: bytes(MAX_AVATAR_BYTES, locale) })}
        </p>
      )}
    </div>
  )
}
