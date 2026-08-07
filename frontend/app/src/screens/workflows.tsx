import { Link, useNavigate } from '@tanstack/react-router'
import { Plus } from 'lucide-react'
import { useState } from 'react'
import { PipelineStrip } from '#/components/environment-pipeline'
import { TEMPLATES } from '#/components/flow/templates'
import { Btn, Empty, Field, Input, Modal, PageHeader, Select, Table, Td, Th } from '#/components/ui'
import {
  createWorkflow,
  listEnvironments,
  listProjects,
  listRefs,
  listWorkflows,
  type Scope,
} from '#/lib/api/client'
import type { Project } from '#/lib/api/types'
import { count, relative } from '#/lib/format'
import { useSpace } from '#/lib/space'
import { cn } from '#/lib/utils'
import { m } from '#/paraglide/messages'
import { getLocale } from '#/paraglide/runtime'

export async function loadWorkflows(scope: Scope) {
  const workflows = await listWorkflows(scope)
  return {
    workflows,
    environments: await listEnvironments(),
    projects: await listProjects(),
    // One pipeline per workflow, so the list can show how far each has gone
    // without a column per environment.
    refsBySlug: Object.fromEntries(
      await Promise.all(workflows.map(async (w) => [w.slug, await listRefs(w.slug)] as const)),
    ),
  }
}

export function WorkflowsScreen({
  workflows: all,
  environments,
  projects,
  refsBySlug,
  scopedProject,
}: Awaited<ReturnType<typeof loadWorkflows>> & {
  /** The project the URL narrows to, or null in the organisation space. */
  scopedProject: Project | null
}) {
  const space = useSpace()
  const locale = getLocale()
  const [newOpen, setNewOpen] = useState(false)
  /* Narrows within whatever the header's scope already allows — it never
     widens it, so a project-scoped session cannot see past its own list. With
     a project already chosen up there this control has nothing left to do, so
     it is not rendered: two filters that mean the same thing invite the reader
     to wonder which one won. */
  const [projectId, setProjectId] = useState('')

  const project = projects.find((p) => p.id === projectId)
  const workflows = scopedProject
    ? all
    : projectId === '__none'
      ? all.filter((w) => !filedIn(projects, w.slug))
      : project
        ? all.filter((w) => project.workflows.includes(w.slug))
        : all

  const newButton = (
    <Btn variant="primary" size="sm" onClick={() => setNewOpen(true)}>
      <Plus className="size-3.5" />
      {m.wf_new()}
    </Btn>
  )

  const dialog = (
    <NewWorkflowDialog open={newOpen} projects={projects} onClose={() => setNewOpen(false)} />
  )

  if (workflows.length === 0) {
    return (
      <>
        <PageHeader title={m.wf_title()} subtitle={m.wf_subtitle()} actions={newButton} />
        <Empty title={m.wf_empty()} hint={m.wf_empty_hint()} action={newButton} />
        {dialog}
      </>
    )
  }

  return (
    <>
      <PageHeader title={m.wf_title()} subtitle={m.wf_subtitle()} actions={newButton} />
      {dialog}

      <div className="flex flex-wrap items-center gap-3 mb-6">
        {scopedProject ? (
          <span className="app-micro text-bone-faint">
            {m.wf_scoped({ project: scopedProject.name })}
          </span>
        ) : (
          <Select
            value={projectId}
            onChange={(e) => setProjectId(e.target.value)}
            aria-label={m.common_project()}
          >
            <option value="">
              {m.common_project()} · {m.common_all()}
            </option>
            {projects.map((p) => (
              <option key={p.id} value={p.id}>
                {p.name}
              </option>
            ))}
            <option value="__none">{m.wf_project_none()}</option>
          </Select>
        )}

        <span className="app-micro text-bone-faint">
          {m.wf_count({
            shown: String(workflows.length),
            total: String(all.length),
          })}
        </span>
      </div>

      <Table>
        <thead>
          <tr>
            <Th>{m.common_workflow()}</Th>
            <Th>{m.wf_trigger()}</Th>
            <Th>{m.env_pipeline()}</Th>
            <Th className="text-right">{m.wf_runs24h()}</Th>
            <Th className="text-right">{m.wf_lastrun()}</Th>
            <Th className="text-right">{m.common_updated()}</Th>
          </tr>
        </thead>
        <tbody>
          {workflows.map((wf) => (
            <tr key={wf.slug} className="group transition-colors hover:bg-copper/5">
              <Td className="p-0 max-w-[380px] whitespace-normal">
                <Link
                  to={space.workflow(wf.slug).to}
                  params={space.workflow(wf.slug).params as never}
                  className="block px-4 py-3"
                >
                  <span className="app-data text-copper group-hover:text-copper-bright transition-colors">
                    {wf.slug}
                  </span>
                  <span className="block text-bone-faint app-micro mt-1">{wf.description}</span>
                </Link>
              </Td>
              <Td className="text-bone-dim">{wf.trigger}</Td>
              <Td>
                <PipelineStrip environments={environments} refs={refsBySlug[wf.slug] ?? []} />
              </Td>
              <Td className="text-right">
                <span className="text-bone-dim">{count(wf.runs24h, locale)}</span>
                {wf.failures24h > 0 && (
                  <span className="text-vermillion ml-2">/ {wf.failures24h}</span>
                )}
              </Td>
              <Td className="text-right text-bone-faint">
                {wf.lastRunAt ? relative(wf.lastRunAt, locale) : '—'}
              </Td>
              <Td className="text-right text-bone-faint">
                {relative(wf.updatedAt, locale)} · {wf.updatedBy}
              </Td>
            </tr>
          ))}
        </tbody>
      </Table>
    </>
  )
}

/** Whether any project has filed this workflow. */
function filedIn(projects: Project[], slug: string): boolean {
  return projects.some((p) => p.workflows.includes(slug))
}

/* Creating a workflow is two decisions — what it is called and what shape it
   starts in — so it is a dialog, not a page. The template drops a real graph
   the operator then edits; nothing here is a wizard step. */
function NewWorkflowDialog({
  open,
  projects,
  onClose,
}: {
  open: boolean
  projects: Project[]
  onClose: () => void
}) {
  const navigate = useNavigate()
  const space = useSpace()
  const [name, setName] = useState('')
  const [description, setDescription] = useState('')
  const [templateId, setTemplateId] = useState(TEMPLATES[0].id)
  const [projectId, setProjectId] = useState('')
  const [error, setError] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)

  const template = TEMPLATES.find((t) => t.id === templateId) ?? TEMPLATES[0]

  const submit = async () => {
    setBusy(true)
    setError(null)
    try {
      const wf = await createWorkflow({
        name,
        description,
        trigger: template.trigger,
        projectId: projectId || null,
        definition: template.build(name.trim()),
      })
      onClose()
      setName('')
      setDescription('')
      await navigate({
        to: space.workflow(wf.slug).to,
        params: space.workflow(wf.slug).params,
      } as never)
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
      wide
      title={m.wf_new()}
      description={m.wf_new_hint()}
      footer={
        <>
          <Btn size="sm" variant="quiet" onClick={onClose}>
            {m.common_cancel()}
          </Btn>
          <Btn size="sm" variant="primary" disabled={!name.trim() || busy} onClick={submit}>
            {m.common_create()}
          </Btn>
        </>
      }
    >
      <Field label={m.common_name()} hint={m.wf_new_name_hint()} error={error ?? undefined}>
        <Input value={name} onChange={(e) => setName(e.target.value)} autoFocus />
      </Field>

      <Field label={m.common_description()}>
        <Input value={description} onChange={(e) => setDescription(e.target.value)} />
      </Field>

      <Field label={m.wf_project()}>
        <Select
          value={projectId}
          onChange={(e) => setProjectId(e.target.value)}
          className="w-full normal-case tracking-normal"
        >
          <option value="">{m.wf_project_none()}</option>
          {projects.map((p) => (
            <option key={p.id} value={p.id}>
              {p.name}
            </option>
          ))}
        </Select>
      </Field>

      <fieldset>
        <legend className="app-label text-bone-faint mb-3">{m.tpl_title()}</legend>
        <div className="grid sm:grid-cols-2 gap-px bg-rule border border-rule">
          {TEMPLATES.map((t) => (
            <label
              key={t.id}
              className={cn(
                'flex gap-3 p-4 bg-ink-raised transition-colors',
                templateId === t.id ? 'bg-copper/8' : 'hover:bg-rule/40',
              )}
            >
              <input
                type="radio"
                name="template"
                value={t.id}
                checked={templateId === t.id}
                onChange={() => setTemplateId(t.id)}
                className="accent-copper mt-1 shrink-0"
              />
              <span className="min-w-0">
                <span className={cn('block', templateId === t.id ? 'text-copper' : 'text-bone')}>
                  {t.label()}
                </span>
                <span className="app-micro text-bone-faint block mt-1 leading-snug">
                  {t.blurb()}
                </span>
              </span>
            </label>
          ))}
        </div>
      </fieldset>
    </Modal>
  )
}
