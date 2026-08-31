import { createFileRoute, redirect, useNavigate } from '@tanstack/react-router'
import { Check, Copy, Terminal } from 'lucide-react'
import { useState } from 'react'
import { Code } from '#/components/code'
import { Btn, Panel } from '#/components/ui'
import { createToken, createWorkflow, listWorkflows, pushDefinition } from '#/lib/api/client'
import { toYaml } from '#/lib/canon'
import { useSpace } from '#/lib/space'
import { definitionOf, TEMPLATES, type Template } from '#/lib/templates'
import { cn } from '#/lib/utils'
import { m } from '#/paraglide/messages'

/* The first ten minutes.

   Somebody who has just made an organisation has an empty product and no idea
   which of two doors to walk through. This is three steps to a workflow they
   can run, and the thing it is really doing is teaching the shape of the
   product on the way past: a workflow is a file, a version is its hash, and
   the terminal and the browser are the same two acts.

   It is skippable from every step and it does not come back. A wizard somebody
   cannot leave is a wizard they resent, and one that reappears is one they
   learn to dismiss without reading.

   It only exists while there is nothing: an organisation with a workflow in it
   has somebody who found their way, and offering them a tour is telling them
   they did not. */

export const Route = createFileRoute('/start')({
  beforeLoad: async () => {
    const workflows = await listWorkflows()
    if (workflows.length > 0) throw redirect({ to: '/' })
  },
  component: Start,
})

type Step = 'template' | 'key' | 'run'

function Start() {
  const space = useSpace()
  const navigate = useNavigate()
  const [step, setStep] = useState<Step>('template')
  const [chosen, setChosen] = useState<Template>(TEMPLATES[0])
  const [secret, setSecret] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)

  const skip = () => navigate({ to: '/' })

  /* One act: the workflow, its first version, and the pointer that makes it
     runnable. Three calls because they are three facts — but a person who
     picked a template meant all three, and making them press "push" and
     "promote" before anything has ever run is teaching the vocabulary at the
     wrong moment. */
  const create = async () => {
    setBusy(true)
    setError(null)
    try {
      const def = definitionOf(chosen)
      await createWorkflow({
        name: chosen.name(),
        description: chosen.blurb(),
        trigger: 'webhook',
        projectId: null,
        definition: def,
      })
      await pushDefinition(def)
      setStep('key')
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setBusy(false)
    }
  }

  const issueKey = async () => {
    setBusy(true)
    setError(null)
    try {
      const { secret: issued } = await createToken({
        name: 'my laptop',
        scopes: ['read', 'write', 'deploy'],
        kind: 'api',
        expiresInDays: null,
      })
      setSecret(issued)
      setStep('run')
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setBusy(false)
    }
  }

  return (
    <div className="max-w-3xl mx-auto py-10 md:py-14 px-5">
      <p className="app-label text-copper pb-4 border-b border-copper-deep">{m.start_eyebrow()}</p>
      <h1 className="app-title text-bone mt-7">{m.start_title()}</h1>
      <p className="text-bone-dim mt-3 max-w-[62ch]">{m.start_lede()}</p>

      {/* Three steps, and which one you are on. Not a progress bar: three
          things worth doing, shown as three things. */}
      <ol className="flex flex-wrap gap-x-6 gap-y-2 mt-8 border-b border-rule pb-4">
        {(
          [
            ['template', m.start_step_template()],
            ['key', m.start_step_key()],
            ['run', m.start_step_run()],
          ] as [Step, string][]
        ).map(([key, label], index) => {
          const done =
            (key === 'template' && step !== 'template') || (key === 'key' && step === 'run')
          return (
            <li
              key={key}
              className={cn(
                'app-label flex items-center gap-2',
                step === key ? 'text-copper' : done ? 'text-bone-dim' : 'text-bone-faint',
              )}
            >
              {done ? (
                <Check className="size-3.5" strokeWidth={2} />
              ) : (
                <span className="app-data">{index + 1}</span>
              )}
              {label}
            </li>
          )
        })}
      </ol>

      {error && (
        <p className="app-data border-l-2 border-vermillion bg-vermillion/8 text-vermillion px-4 py-3 mt-6">
          {error}
        </p>
      )}

      {step === 'template' && (
        <section className="mt-8">
          <div className="grid gap-3">
            {TEMPLATES.map((template) => (
              <button
                key={template.slug}
                type="button"
                onClick={() => setChosen(template)}
                aria-current={chosen.slug === template.slug ? 'true' : undefined}
                className={cn(
                  'text-left border p-4 transition-colors',
                  chosen.slug === template.slug
                    ? 'border-copper bg-copper/6'
                    : 'border-rule hover:border-copper-deep',
                )}
              >
                <p className="app-data text-bone">{template.name()}</p>
                <p className="text-bone-dim mt-1">{template.blurb()}</p>
                {/* What it teaches, rather than what it contains. A list of
                    node types tells somebody nothing they can act on. */}
                <p className="app-micro text-bone-faint mt-2 max-w-[70ch]">{template.teaches()}</p>
              </button>
            ))}
          </div>

          <details className="mt-4">
            <summary className="app-micro text-bone-faint cursor-pointer hover:text-copper transition-colors">
              {m.start_show_file()}
            </summary>
            <div className="mt-3">
              <Code code={toYaml(definitionOf(chosen))} lang="yaml" />
              <p className="app-micro text-bone-faint mt-3 max-w-[70ch]">{m.start_file_note()}</p>
            </div>
          </details>

          <div className="flex flex-wrap gap-3 mt-8">
            <Btn variant="primary" onClick={() => void create()} disabled={busy}>
              {busy ? m.start_creating() : m.start_create()}
            </Btn>
            <Btn variant="quiet" onClick={skip}>
              {m.start_skip()}
            </Btn>
          </div>
        </section>
      )}

      {step === 'key' && (
        <section className="mt-8">
          <h2 className="app-data text-bone">{m.start_key_title()}</h2>
          <p className="text-bone-dim mt-2 max-w-[62ch]">{m.start_key_lede()}</p>

          <div className="flex flex-wrap gap-3 mt-6">
            <Btn variant="primary" onClick={() => void issueKey()} disabled={busy}>
              {busy ? m.start_issuing() : m.start_issue_key()}
            </Btn>
            <Btn variant="quiet" onClick={() => setStep('run')}>
              {m.start_key_later()}
            </Btn>
          </div>
        </section>
      )}

      {step === 'run' && (
        <section className="mt-8">
          {secret && <KeyOnce secret={secret} />}

          <Panel label={m.start_run_title()} className="mt-6">
            <p className="text-bone-dim max-w-[62ch]">{m.start_run_lede()}</p>
            <div className="mt-4">
              <Code
                code={
                  secret
                    ? `trazium login --token ${secret}\ntrazium promote ${chosen.slug} --env prod --def ${chosen.slug}.yaml\ntrazium runs`
                    : `trazium promote ${chosen.slug} --env prod --def ${chosen.slug}.yaml\ntrazium runs`
                }
                lang="bash"
              />
            </div>
          </Panel>

          <div className="flex flex-wrap gap-3 mt-8">
            <Btn
              variant="primary"
              onClick={() => {
                const to = space.workflow(chosen.slug)
                void navigate({ to: to.to, params: to.params as never })
              }}
            >
              {m.start_open_editor()}
            </Btn>
            <Btn variant="quiet" onClick={skip}>
              {m.start_done()}
            </Btn>
          </div>
        </section>
      )}
    </div>
  )
}

/* The one moment the secret exists.
 *
 * It comes back from the call that issued it and from nowhere else — the
 * server keeps an argon2 hash and the prefix — so this says so plainly rather
 * than letting somebody discover it by closing the tab.
 */
function KeyOnce({ secret }: { secret: string }) {
  const [copied, setCopied] = useState(false)

  return (
    <Panel label={m.start_key_issued()} tone="default">
      <div className="flex flex-wrap items-center gap-3">
        <code className="app-data text-copper break-all min-w-0">{secret}</code>
        <Btn
          size="sm"
          variant="ghost"
          className="ml-auto shrink-0"
          onClick={() => {
            void navigator.clipboard.writeText(secret)
            setCopied(true)
          }}
        >
          {copied ? <Check className="size-3.5" /> : <Copy className="size-3.5" />}
          {copied ? m.common_copied() : m.common_copy()}
        </Btn>
      </div>
      <p className="app-micro text-bone-faint mt-3 max-w-[62ch]">
        <Terminal className="size-3.5 inline mr-1.5 -mt-0.5" />
        {m.start_key_once()}
      </p>
    </Panel>
  )
}
