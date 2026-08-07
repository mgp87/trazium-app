import { useForm } from '@tanstack/react-form'
import { createFileRoute } from '@tanstack/react-router'
import { ArrowDown, ArrowUp, Lock, Plus, Trash2 } from 'lucide-react'
import { useMemo, useState } from 'react'
import { z } from 'zod'
import { Btn, Field, Input, Modal, PageHeader, Panel, Select, Stamp } from '#/components/ui'
import { listEnvironments, listSecrets } from '#/lib/api/client'
import type { EnvironmentDef, Secret } from '#/lib/api/types'
import { environmentSchema } from '#/lib/schema'
import { m } from '#/paraglide/messages'

export const Route = createFileRoute('/environments')({
  loader: async () => ({
    environments: await listEnvironments(),
    secrets: await listSecrets(),
  }),
  component: Environments,
})

/* The ladder is the customer's, not ours.

   How many stages a workflow crosses before production is an organisational
   question — some teams have two, a bank has seven with different sign-offs at
   each. So the ladder is data: any number of stages, in any order, named by
   whoever owns the process.

   Two are fixed. `draft` exists because a definition has to start somewhere
   that holds no pointer, and `prod` because promotion has to end somewhere.
   Neither is forced into use: a definition can sit in draft forever, and a
   team that deploys straight to production has a two-rung ladder. Everything
   between them is added, renamed, reordered and removed here. */
function Environments() {
  const { environments, secrets } = Route.useLoaderData()
  const [ladder, setLadder] = useState<EnvironmentDef[]>(() =>
    [...environments].sort((a, b) => a.rank - b.rank),
  )
  const [adding, setAdding] = useState(false)

  /* Rank is the promotion order, so it is derived from position rather than
     stored per row — otherwise a reorder means editing every row. */
  const ranked = (list: EnvironmentDef[]) => list.map((e, i) => ({ ...e, rank: i }))

  const move = (slug: string, by: -1 | 1) => {
    setLadder((prev) => {
      const i = prev.findIndex((e) => e.slug === slug)
      const j = i + by
      /* Draft is always the source and prod always the last rung, so nothing
         moves past either of them. */
      if (j < 1 || j > prev.length - 2) return prev
      const next = [...prev]
      ;[next[i], next[j]] = [next[j], next[i]]
      return ranked(next)
    })
  }

  const rename = (slug: string, name: string) =>
    setLadder((prev) => prev.map((e) => (e.slug === slug ? { ...e, name } : e)))

  const remove = (slug: string) => setLadder((prev) => ranked(prev.filter((e) => e.slug !== slug)))

  const add = (env: { slug: string; name: string; protectedEnv: boolean }) =>
    setLadder((prev) =>
      ranked([
        ...prev.slice(0, prev.length - 1),
        {
          slug: env.slug,
          name: env.name,
          rank: 0,
          kind: env.protectedEnv ? 'protected' : 'standard',
          mandatory: false,
          description: '',
        },
        prev[prev.length - 1],
      ]),
    )

  return (
    <>
      <PageHeader
        title={m.envs_title()}
        subtitle={m.envs_subtitle()}
        actions={
          <Btn variant="primary" size="sm" onClick={() => setAdding((v) => !v)}>
            <Plus className="size-3.5" />
            {m.envs_new()}
          </Btn>
        }
      />

      <NewEnvironment
        open={adding}
        taken={ladder.map((e) => e.slug)}
        onClose={() => setAdding(false)}
        onAdd={(env) => {
          add(env)
          setAdding(false)
        }}
      />

      <Panel
        label={m.envs_ladder()}
        meta={m.envs_count({ count: String(ladder.length) })}
        bodyClassName="p-0"
      >
        <ol>
          {ladder.map((env, i) => (
            <li key={env.slug} className="border-b border-rule last:border-b-0 px-4 py-4">
              <div className="flex flex-wrap items-start gap-x-4 gap-y-3">
                <span className="app-data text-bone-faint w-6 shrink-0 pt-2">
                  {String(i).padStart(2, '0')}
                </span>

                <div className="min-w-0 flex-1 basis-56">
                  <label className="block">
                    <span className="sr-only">{m.envs_name()}</span>
                    <input
                      value={env.name}
                      onChange={(e) => rename(env.slug, e.target.value)}
                      className="w-full bg-transparent text-bone border-0 border-b border-transparent hover:border-rule focus:border-copper focus:outline-none py-1 transition-colors"
                    />
                  </label>
                  <p className="app-micro text-bone-faint mt-1.5 flex flex-wrap items-center gap-x-3 gap-y-1">
                    <span className="app-data">{env.slug}</span>
                    {env.mandatory && (
                      <span className="inline-flex items-center gap-1">
                        <Lock className="size-3" />
                        {m.envs_required()}
                      </span>
                    )}
                    <Coverage env={env} secrets={secrets} />
                  </p>
                </div>

                <span className="flex items-center gap-2 ml-auto">
                  {env.kind === 'protected' && <Stamp tone="wait">{m.env_protected()}</Stamp>}
                  <Btn
                    size="sm"
                    variant="quiet"
                    aria-label={m.envs_move_up()}
                    disabled={i <= 1 || env.mandatory}
                    onClick={() => move(env.slug, -1)}
                  >
                    <ArrowUp className="size-3.5" />
                  </Btn>
                  <Btn
                    size="sm"
                    variant="quiet"
                    aria-label={m.envs_move_down()}
                    disabled={i >= ladder.length - 2 || env.mandatory}
                    onClick={() => move(env.slug, 1)}
                  >
                    <ArrowDown className="size-3.5" />
                  </Btn>
                  <Btn
                    size="sm"
                    variant="quiet"
                    aria-label={m.envs_delete()}
                    disabled={env.mandatory}
                    onClick={() => remove(env.slug)}
                  >
                    <Trash2 className="size-3.5" />
                  </Btn>
                </span>
              </div>
            </li>
          ))}
        </ol>
      </Panel>

      <p className="app-micro text-bone-faint mt-4 max-w-[64ch]">{m.envs_note()}</p>
    </>
  )
}

/** Which credentials have a value here. A stage missing one cannot be promoted into. */
function Coverage({ env, secrets }: { env: EnvironmentDef; secrets: Secret[] }) {
  const { set, total } = useMemo(() => {
    const relevant = secrets.filter((s) => s.referencedBy.length > 0)
    return {
      set: relevant.filter((s) => s.setIn.includes(env.slug)).length,
      total: relevant.length,
    }
  }, [env.slug, secrets])

  if (env.kind === 'draft') return null
  return (
    <span className={set < total ? 'text-vermillion' : undefined}>
      {m.envs_credentials({ set: String(set), total: String(total) })}
    </span>
  )
}

const newEnvironmentSchema = z.object({
  slug: environmentSchema,
  name: z.string().trim().min(1, 'give the stage a name'),
})

function NewEnvironment({
  open,
  taken,
  onClose,
  onAdd,
}: {
  open: boolean
  taken: string[]
  onClose: () => void
  onAdd: (env: { slug: string; name: string; protectedEnv: boolean }) => void
}) {
  const [protectedEnv, setProtectedEnv] = useState(false)

  const form = useForm({
    defaultValues: { slug: '', name: '' },
    validators: {
      onChange: newEnvironmentSchema.refine((v) => !taken.includes(v.slug), {
        path: ['slug'],
        message: 'that slug is already a stage',
      }),
    },
    onSubmit: async ({ value }) => {
      // POST /v1/environments — the ladder is org-wide, so this is an org write.
      onAdd({ ...value, protectedEnv })
      form.reset()
    },
  })

  return (
    <Modal open={open} onClose={onClose} title={m.envs_new()} description={m.env_new_hint()}>
      <form
        className="grid gap-5 sm:grid-cols-2"
        onSubmit={(e) => {
          e.preventDefault()
          void form.handleSubmit()
        }}
      >
        <form.Field name="slug">
          {(field) => (
            <Field
              label={m.envs_slug()}
              hint={m.envs_slug_hint()}
              error={field.state.meta.isTouched ? field.state.meta.errors[0]?.message : undefined}
            >
              <Input
                value={field.state.value}
                onChange={(e) => field.handleChange(e.target.value)}
                onBlur={field.handleBlur}
                placeholder="pre-prod"
              />
            </Field>
          )}
        </form.Field>

        <form.Field name="name">
          {(field) => (
            <Field
              label={m.envs_name()}
              error={field.state.meta.isTouched ? field.state.meta.errors[0]?.message : undefined}
            >
              <Input
                value={field.state.value}
                onChange={(e) => field.handleChange(e.target.value)}
                onBlur={field.handleBlur}
                placeholder="Pre-production"
              />
            </Field>
          )}
        </form.Field>

        <Field label={m.envs_kind()} hint={m.envs_kind_hint()}>
          <Select
            value={protectedEnv ? 'protected' : 'standard'}
            onChange={(e) => setProtectedEnv(e.target.value === 'protected')}
          >
            <option value="standard">{m.envs_kind_standard()}</option>
            <option value="protected">{m.envs_kind_protected()}</option>
          </Select>
        </Field>

        <form.Subscribe selector={(s) => [s.canSubmit, s.isSubmitting] as const}>
          {([canSubmit, isSubmitting]) => (
            <div className="flex items-end justify-end gap-2 sm:col-span-2">
              <Btn variant="quiet" size="sm" onClick={onClose}>
                {m.common_cancel()}
              </Btn>
              <Btn type="submit" variant="primary" size="sm" disabled={!canSubmit || isSubmitting}>
                {m.envs_add()}
              </Btn>
            </div>
          )}
        </form.Subscribe>
      </form>
    </Modal>
  )
}
