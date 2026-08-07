import { createFileRoute, Link, useRouter } from '@tanstack/react-router'
import { ArrowRight, Pencil, Plus, Users } from 'lucide-react'
import { useState } from 'react'
import { Btn, Empty, Field, Input, Modal, PageHeader, Panel, Select, Stamp } from '#/components/ui'
import {
  createProject,
  deleteProject,
  listMembers,
  listProjects,
  listWorkflows,
  setProjectMembers,
  updateProject,
} from '#/lib/api/client'
import type { Member, Project, Role } from '#/lib/api/types'
import { count, relative } from '#/lib/format'
import { cn } from '#/lib/utils'
import { m } from '#/paraglide/messages'
import { getLocale } from '#/paraglide/runtime'

/* Starting points, not a taxonomy. Whatever the organisation types becomes a
   suggestion for the next project through the datalist. */
const TAG_SUGGESTIONS = [
  'Finance',
  'Customer support',
  'People',
  'Platform',
  'Sales',
  'Marketing',
  'Compliance',
]

/* Job titles, not permissions. Nothing downstream reads these. */
const TITLE_SUGGESTIONS = [
  'Tech lead',
  'Engineering manager',
  'Architect',
  'Developer',
  'Analyst',
  'Compliance',
  'Product owner',
]

const ROLE_LABEL: Record<Role, () => string> = {
  owner: m.role_owner,
  admin: m.role_admin,
  developer: m.role_developer,
  auditor: m.role_auditor,
}

export const Route = createFileRoute('/projects/')({
  loader: async () => ({
    projects: await listProjects(),
    members: await listMembers(),
    workflows: await listWorkflows(),
  }),
  component: Projects,
})

function Projects() {
  const { projects, members, workflows } = Route.useLoaderData()
  const router = useRouter()
  const locale = getLocale()
  const [newOpen, setNewOpen] = useState(false)
  const [assigning, setAssigning] = useState<Project | null>(null)
  const [editing, setEditing] = useState<Project | null>(null)

  const byId = new Map(members.map((mem) => [mem.id, mem]))
  const nameOf = (slug: string) => workflows.find((w) => w.slug === slug)?.name ?? slug

  const newButton = (
    <Btn variant="primary" size="sm" onClick={() => setNewOpen(true)}>
      <Plus className="size-3.5" />
      {m.projects_new()}
    </Btn>
  )

  return (
    <>
      <PageHeader title={m.projects_title()} subtitle={m.projects_subtitle()} actions={newButton} />

      {projects.length === 0 ? (
        <Empty title={m.projects_empty()} hint={m.projects_empty_hint()} action={newButton} />
      ) : (
        <div className="grid gap-6 lg:grid-cols-2">
          {projects.map((project) => (
            <Panel
              key={project.id}
              label={project.name}
              meta={project.tag ? <Stamp tone="neutral">{project.tag}</Stamp> : undefined}
              actions={
                <>
                  <Btn variant="quiet" size="sm" onClick={() => setEditing(project)}>
                    <Pencil className="size-3.5" />
                    {m.projects_edit()}
                  </Btn>
                  <Btn variant="quiet" size="sm" onClick={() => setAssigning(project)}>
                    <Users className="size-3.5" />
                    {m.projects_assign()}
                  </Btn>
                  {/* The missing verb on this page. Edit and Assign manage a
                      project; this one enters it — a real link into the
                      project's own URL space, so it can be shared. */}
                  <Link
                    to="/projects/$projectSlug"
                    params={{ projectSlug: project.slug }}
                    className="app-label inline-flex items-center gap-2 border border-rule px-3 py-1.5 text-bone hover:text-copper hover:border-copper transition-colors duration-150"
                  >
                    {m.projects_open()}
                    <ArrowRight className="size-3.5" />
                  </Link>
                </>
              }
              bodyClassName="p-0"
            >
              <p className="text-bone-dim px-4 py-4 border-b border-rule max-w-[68ch]">
                {project.description}
              </p>

              <div className="grid sm:grid-cols-2 divide-y sm:divide-y-0 sm:divide-x divide-rule">
                <section className="px-4 py-4">
                  <p className="app-label text-bone-faint mb-3">
                    {m.projects_members()} · {count(project.members.length, locale)}
                  </p>
                  <ul className="grid gap-2">
                    {project.members.map((grant) => {
                      const member = byId.get(grant.memberId)
                      if (!member) return null
                      return (
                        <li key={grant.memberId} className="flex items-center gap-3 min-w-0">
                          <span className="min-w-0 flex-1">
                            <span className="text-bone truncate block font-sans">
                              {member.name}
                            </span>
                            {grant.title && (
                              <span className="app-micro text-bone-faint truncate block">
                                {grant.title}
                              </span>
                            )}
                          </span>
                          <Stamp tone={grant.role === 'auditor' ? 'neutral' : 'wait'}>
                            {ROLE_LABEL[grant.role]()}
                          </Stamp>
                        </li>
                      )
                    })}
                  </ul>
                </section>

                <section className="px-4 py-4">
                  <p className="app-label text-bone-faint mb-3">
                    {m.projects_workflows()} · {count(project.workflows.length, locale)}
                  </p>
                  {project.workflows.length === 0 ? (
                    <p className="app-micro text-bone-faint">{m.common_none()}</p>
                  ) : (
                    <ul className="grid gap-2">
                      {project.workflows.map((slug) => (
                        <li key={slug} className="min-w-0">
                          <Link
                            to="/workflows/$slug"
                            params={{ slug }}
                            className="text-copper hover:text-copper-bright transition-colors truncate block"
                          >
                            {nameOf(slug)}
                          </Link>
                        </li>
                      ))}
                    </ul>
                  )}
                </section>
              </div>

              <dl className="app-micro text-bone-faint px-4 py-3 border-t border-rule grid sm:grid-cols-3 gap-x-4 gap-y-1.5">
                <span className="min-w-0">
                  <dt className="inline text-bone-faint">{m.projects_owner()}: </dt>
                  <dd className="inline text-bone-dim">
                    {byId.get(project.ownerId ?? '')?.name ?? m.common_none()}
                  </dd>
                </span>
                <span className="min-w-0">
                  <dt className="inline">{m.projects_created()}: </dt>
                  <dd className="inline">
                    {relative(project.createdAt, locale)} · {project.createdBy}
                  </dd>
                </span>
                <span className="min-w-0">
                  <dt className="inline">{m.projects_updated()}: </dt>
                  <dd className="inline">
                    {relative(project.updatedAt, locale)} · {project.updatedBy}
                  </dd>
                </span>
              </dl>
            </Panel>
          ))}
        </div>
      )}

      <NewProjectDialog
        open={newOpen}
        members={members}
        onClose={() => setNewOpen(false)}
        onCreated={() => router.invalidate()}
      />

      <EditProjectDialog
        project={editing}
        members={members}
        workflows={workflows.map((w) => ({ slug: w.slug, name: w.name }))}
        onClose={() => setEditing(null)}
        onSaved={() => router.invalidate()}
      />

      <AssignDialog
        project={assigning}
        members={members}
        onClose={() => setAssigning(null)}
        onSaved={() => router.invalidate()}
      />
    </>
  )
}

function NewProjectDialog({
  open,
  members,
  onClose,
  onCreated,
}: {
  open: boolean
  members: Member[]
  onClose: () => void
  onCreated: () => void
}) {
  const [name, setName] = useState('')
  const [description, setDescription] = useState('')
  const [tag, setTag] = useState('')
  const [picked, setPicked] = useState<string[]>([])
  const [error, setError] = useState<string | null>(null)

  const submit = async () => {
    try {
      await createProject({ name, description, tag, memberIds: picked })
      onCreated()
      onClose()
      setName('')
      setDescription('')
      setPicked([])
      setError(null)
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    }
  }

  return (
    <Modal
      open={open}
      onClose={onClose}
      title={m.projects_new()}
      description={m.projects_new_hint()}
      footer={
        <>
          <Btn size="sm" variant="quiet" onClick={onClose}>
            {m.common_cancel()}
          </Btn>
          <Btn size="sm" variant="primary" disabled={!name.trim()} onClick={submit}>
            {m.common_create()}
          </Btn>
        </>
      }
    >
      <Field label={m.common_name()} error={error ?? undefined}>
        <Input value={name} onChange={(e) => setName(e.target.value)} />
      </Field>
      <Field label={m.common_description()}>
        <Input value={description} onChange={(e) => setDescription(e.target.value)} />
      </Field>
      <Field label={m.projects_tag()} hint={m.projects_tag_hint()}>
        <Input
          list="project-tags"
          value={tag}
          onChange={(e) => setTag(e.target.value)}
          placeholder="Finance"
        />
        {/* Free text with the existing tags offered: consistency without a
            fixed list somebody has to maintain. */}
        <datalist id="project-tags">
          {TAG_SUGGESTIONS.map((t) => (
            <option key={t} value={t} />
          ))}
        </datalist>
      </Field>
      <MemberPicker members={members} picked={picked} onChange={setPicked} />
    </Modal>
  )
}

function AssignDialog({
  project,
  members,
  onClose,
  onSaved,
}: {
  project: Project | null
  members: Member[]
  onClose: () => void
  onSaved: () => void
}) {
  /* Keyed by project id so reopening on a different project starts from that
     project's grants rather than the last one's. */
  const [draft, setDraft] = useState<{ memberId: string; role: Role; title?: string }[]>([])
  const [forId, setForId] = useState<string | null>(null)

  if (project && forId !== project.id) {
    setForId(project.id)
    setDraft(project.members)
    return null
  }

  return (
    <Modal
      open={Boolean(project)}
      onClose={onClose}
      title={project ? `${m.projects_assign()} · ${project.name}` : m.projects_assign()}
      description={m.projects_assign_hint()}
      footer={
        <>
          <Btn size="sm" variant="quiet" onClick={onClose}>
            {m.common_cancel()}
          </Btn>
          <Btn
            size="sm"
            variant="primary"
            onClick={async () => {
              if (project) await setProjectMembers(project.id, draft)
              onSaved()
              onClose()
            }}
          >
            {m.common_save()}
          </Btn>
        </>
      }
    >
      <datalist id="member-titles">
        {TITLE_SUGGESTIONS.map((t) => (
          <option key={t} value={t} />
        ))}
      </datalist>

      <ul className="border border-rule divide-y divide-rule">
        {members.map((member) => {
          const grant = draft.find((g) => g.memberId === member.id)
          return (
            <li key={member.id} className="grid gap-2 px-4 py-3">
              <div className="flex flex-wrap items-center gap-3">
                <label className="flex items-center gap-3 flex-1 min-w-0">
                  <input
                    type="checkbox"
                    checked={Boolean(grant)}
                    onChange={(e) =>
                      setDraft((prev) =>
                        e.target.checked
                          ? [...prev, { memberId: member.id, role: member.role }]
                          : prev.filter((g) => g.memberId !== member.id),
                      )
                    }
                    className="size-4 accent-copper shrink-0"
                  />
                  <span className="min-w-0">
                    <span className="block text-bone truncate font-sans">{member.name}</span>
                    <span className="app-micro text-bone-faint truncate block">{member.email}</span>
                  </span>
                </label>

                <Select
                  value={grant?.role ?? member.role}
                  disabled={!grant}
                  onChange={(e) =>
                    setDraft((prev) =>
                      prev.map((g) =>
                        g.memberId === member.id ? { ...g, role: e.target.value as Role } : g,
                      ),
                    )
                  }
                  className={cn('shrink-0', !grant && 'opacity-40')}
                >
                  {(Object.keys(ROLE_LABEL) as Role[]).map((role) => (
                    <option key={role} value={role}>
                      {ROLE_LABEL[role]()}
                    </option>
                  ))}
                </Select>
              </div>

              {/* The title carries no permission. It is here because "who is
                  the architect on this" is a question people ask and a role
                  model has no business answering. */}
              {grant && (
                <label className="flex items-center gap-3 pl-7">
                  <span className="app-label text-bone-faint shrink-0">
                    {m.projects_member_title()}
                  </span>
                  <input
                    list="member-titles"
                    value={grant.title ?? ''}
                    placeholder={m.projects_member_title_hint()}
                    onChange={(e) =>
                      setDraft((prev) =>
                        prev.map((g) =>
                          g.memberId === member.id ? { ...g, title: e.target.value } : g,
                        ),
                      )
                    }
                    className="flex-1 min-w-0 bg-transparent text-bone-dim border-0 border-b border-rule py-1 focus:outline-none focus:border-copper transition-colors"
                  />
                </label>
              )}
            </li>
          )
        })}
      </ul>
    </Modal>
  )
}

function MemberPicker({
  members,
  picked,
  onChange,
}: {
  members: Member[]
  picked: string[]
  onChange: (next: string[]) => void
}) {
  return (
    <fieldset>
      <legend className="app-label text-bone-faint mb-2">{m.projects_members()}</legend>
      <ul className="border border-rule divide-y divide-rule max-h-64 overflow-y-auto">
        {members.map((member) => (
          <li key={member.id}>
            <label className="flex items-center gap-3 px-4 py-2.5">
              <input
                type="checkbox"
                checked={picked.includes(member.id)}
                onChange={(e) =>
                  onChange(
                    e.target.checked
                      ? [...picked, member.id]
                      : picked.filter((id) => id !== member.id),
                  )
                }
                className="size-4 accent-copper shrink-0"
              />
              <span className="min-w-0">
                <span className="block text-bone truncate font-sans">{member.name}</span>
                <span className="app-micro text-bone-faint truncate block">{member.email}</span>
              </span>
            </label>
          </li>
        ))}
      </ul>
    </fieldset>
  )
}

/* Editing a project is renaming it, tagging it, and deciding which workflows
   it files. The slug is left alone on purpose — the scope switcher and every
   bookmark point at it, and a rename that breaks those is one nobody wanted. */
function EditProjectDialog({
  project,
  workflows,
  members,
  onClose,
  onSaved,
}: {
  project: Project | null
  workflows: { slug: string; name: string }[]
  members: Member[]
  onClose: () => void
  onSaved: () => void
}) {
  const [forId, setForId] = useState<string | null>(null)
  const [name, setName] = useState('')
  const [description, setDescription] = useState('')
  const [tag, setTag] = useState('')
  const [filed, setFiled] = useState<string[]>([])
  const [owner, setOwner] = useState<string | null>(null)
  const [confirmDelete, setConfirmDelete] = useState(false)

  if (project && forId !== project.id) {
    setForId(project.id)
    setName(project.name)
    setDescription(project.description)
    setTag(project.tag)
    setFiled(project.workflows)
    setOwner(project.ownerId)
    setConfirmDelete(false)
    return null
  }

  return (
    <Modal
      open={Boolean(project)}
      onClose={onClose}
      title={project ? `${m.projects_edit()} · ${project.name}` : m.projects_edit()}
      description={m.projects_edit_hint()}
      footer={
        <>
          <Btn size="sm" variant="quiet" onClick={onClose}>
            {m.common_cancel()}
          </Btn>
          <Btn
            size="sm"
            variant="primary"
            disabled={!name.trim()}
            onClick={async () => {
              if (project) {
                await updateProject(project.id, {
                  name: name.trim(),
                  description: description.trim(),
                  tag: tag.trim(),
                  ownerId: owner,
                  workflows: filed,
                })
              }
              onSaved()
              onClose()
            }}
          >
            {m.common_save()}
          </Btn>
        </>
      }
    >
      <Field label={m.common_name()}>
        <Input value={name} onChange={(e) => setName(e.target.value)} />
      </Field>

      <Field label={m.common_description()}>
        <Input value={description} onChange={(e) => setDescription(e.target.value)} />
      </Field>

      <Field label={m.projects_tag()} hint={m.projects_tag_hint()}>
        <Input list="project-tags" value={tag} onChange={(e) => setTag(e.target.value)} />
      </Field>

      <Field label={m.projects_owner()} hint={m.projects_owner_hint()}>
        <Select
          value={owner ?? ''}
          onChange={(e) => setOwner(e.target.value || null)}
          className="w-full normal-case tracking-normal"
        >
          <option value="">{m.common_none()}</option>
          {(project?.members ?? []).map((grant) => (
            <option key={grant.memberId} value={grant.memberId}>
              {members.find((mem) => mem.id === grant.memberId)?.name ?? grant.memberId}
            </option>
          ))}
        </Select>
      </Field>

      <fieldset>
        <legend className="app-label text-bone-faint mb-2">{m.projects_workflows()}</legend>
        <ul className="border border-rule divide-y divide-rule max-h-56 overflow-y-auto">
          {workflows.map((w) => (
            <li key={w.slug}>
              <label className="flex items-center gap-3 px-4 py-2.5">
                <input
                  type="checkbox"
                  checked={filed.includes(w.slug)}
                  onChange={(e) =>
                    setFiled((prev) =>
                      e.target.checked ? [...prev, w.slug] : prev.filter((s) => s !== w.slug),
                    )
                  }
                  className="size-4 accent-copper shrink-0"
                />
                <span className="min-w-0">
                  <span className="block text-bone truncate">{w.name}</span>
                  <span className="app-micro text-bone-faint truncate block">{w.slug}</span>
                </span>
              </label>
            </li>
          ))}
        </ul>
      </fieldset>

      {/* Deleting takes two clicks, and the second one says what survives. */}
      <div className="border-t border-rule pt-4">
        {confirmDelete ? (
          <div className="grid gap-3">
            <p className="app-micro text-vermillion max-w-[52ch]">{m.projects_delete_confirm()}</p>
            <span className="flex gap-2">
              <Btn size="sm" variant="quiet" onClick={() => setConfirmDelete(false)}>
                {m.common_cancel()}
              </Btn>
              <Btn
                size="sm"
                variant="danger"
                onClick={async () => {
                  if (project) await deleteProject(project.id)
                  onSaved()
                  onClose()
                }}
              >
                {m.projects_delete()}
              </Btn>
            </span>
          </div>
        ) : (
          <Btn size="sm" variant="danger" onClick={() => setConfirmDelete(true)}>
            {m.projects_delete()}
          </Btn>
        )}
      </div>
    </Modal>
  )
}
