/* How this workflow starts.

   Three origins, and a person configuring them wants different things from
   each: a webhook needs a URL to paste somewhere else, a schedule needs to be
   believed ("when does this actually next run?"), and running by hand needs one
   button.

   The next firings come from the API, computed by the parser that does the
   firing. A cron preview calculated in the browser would eventually disagree
   with the server about a leap second, a timezone, or a five-field expression,
   and the disagreement would be invisible until somebody's nightly job ran an
   hour late. */

import { Check, Copy, FlaskConical, Play, RefreshCw } from 'lucide-react'
import { useCallback, useEffect, useState } from 'react'
import { Btn, Empty } from '#/components/ui'
import {
  createWebhook,
  getSchedule,
  listWebhooks,
  type ScheduleOf,
  startRun,
  type Webhook,
} from '#/lib/api/client'
import { m } from '#/paraglide/messages'

export function TriggersPanel({
  slug,
  envs,
  nodes,
}: {
  slug: string
  envs: string[]
  /** The definition's node ids, for the fault selector. */
  nodes: string[]
}) {
  const [hooks, setHooks] = useState<Webhook[] | null>(null)
  const [schedules, setSchedules] = useState<ScheduleOf[]>([])
  const [note, setNote] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  /* Faults to inject on the next test run, by node. A test run makes no
     external call — a faulted node produces the fault instead of executing —
     so this is safe to run against any environment. */
  const [faults, setFaults] = useState<Record<string, string>>({})

  const load = useCallback(async () => {
    /* Both are best-effort: a person without `deploy` can still read the
       schedule, and neither absence is worth an error card. */
    setHooks(await listWebhooks(slug).catch(() => []))
    setSchedules(await getSchedule(slug).catch(() => []))
  }, [slug])

  useEffect(() => {
    void load()
  }, [load])

  const rotate = async (env: string) => {
    setBusy(true)
    setNote(null)
    try {
      const hook = await createWebhook(slug, env)
      setNote(`${env}: ${hook.url}`)
      await load()
    } catch (e) {
      setNote(e instanceof Error ? e.message : 'that was refused')
    } finally {
      setBusy(false)
    }
  }

  const runNow = async (env: string) => {
    setBusy(true)
    setNote(null)
    try {
      const run = await startRun({ workflow: slug, env, input: {} })
      setNote(`${env}: run ${run.id} queued`)
    } catch (e) {
      setNote(e instanceof Error ? e.message : 'that was refused')
    } finally {
      setBusy(false)
    }
  }

  const runTest = async (env: string) => {
    setBusy(true)
    setNote(null)
    try {
      const active = Object.fromEntries(Object.entries(faults).filter(([, k]) => k))
      const run = await startRun({ workflow: slug, env, input: {}, faults: active })
      setNote(`${env}: test run ${run.id} queued`)
    } catch (e) {
      setNote(e instanceof Error ? e.message : 'that was refused')
    } finally {
      setBusy(false)
    }
  }

  return (
    <div className="p-4 space-y-6">
      <section>
        <h3 className="app-label text-bone-faint mb-2">{m.triggers_webhook()}</h3>
        {hooks && hooks.length > 0 ? (
          <ul className="space-y-3">
            {hooks.map((hook) => (
              <li key={hook.env} className="space-y-1">
                <div className="app-label text-bone">{hook.env}</div>
                <CopyLine value={hook.url} />
                {hook.secret ? (
                  <div className="app-micro text-bone-faint">
                    {m.triggers_signed()} <CopyLine value={hook.secret} muted />
                  </div>
                ) : null}
                <button
                  type="button"
                  className="app-micro text-bone-faint hover:text-copper transition-colors inline-flex items-center gap-1"
                  disabled={busy}
                  onClick={() => void rotate(hook.env)}
                >
                  <RefreshCw className="size-3" />
                  {m.triggers_rotate()}
                </button>
              </li>
            ))}
          </ul>
        ) : (
          <Empty title={m.triggers_no_webhook()} />
        )}

        <div className="flex flex-wrap gap-2 mt-3">
          {envs.map((env) => (
            <Btn
              key={env}
              size="sm"
              variant="ghost"
              disabled={busy}
              onClick={() => void rotate(env)}
            >
              {m.triggers_create_for({ env })}
            </Btn>
          ))}
        </div>
      </section>

      <section>
        <h3 className="app-label text-bone-faint mb-2">{m.triggers_schedule()}</h3>
        {schedules.length > 0 ? (
          <ul className="space-y-3">
            {schedules.map((s) => (
              <li key={s.env}>
                <div className="app-label text-bone">
                  {s.env} <span className="app-data text-copper">{s.cron}</span>
                </div>
                <ul className="app-micro text-bone-faint">
                  {s.nextRuns.map((at) => (
                    <li key={at}>{new Date(at).toLocaleString()}</li>
                  ))}
                </ul>
              </li>
            ))}
          </ul>
        ) : (
          <Empty title={m.triggers_no_schedule()} />
        )}
      </section>

      <section>
        <h3 className="app-label text-bone-faint mb-2">{m.triggers_manual()}</h3>
        <div className="flex flex-wrap gap-2">
          {envs.map((env) => (
            <Btn
              key={env}
              size="sm"
              variant="primary"
              disabled={busy}
              onClick={() => void runNow(env)}
            >
              <Play className="size-3.5" />
              {m.triggers_run_in({ env })}
            </Btn>
          ))}
        </div>
      </section>

      {note ? <p className="app-data text-bone-faint break-all">{note}</p> : null}

      <section>
        <h3 className="app-label text-bone-faint mb-2">{m.faults_title()}</h3>
        <p className="app-micro text-bone-faint mb-3 max-w-[60ch]">{m.faults_lede()}</p>
        <ul className="space-y-2">
          {nodes.map((node) => (
            <li key={node} className="flex items-center gap-3">
              <code className="app-data text-bone min-w-0 flex-1 truncate">{node}</code>
              <select
                value={faults[node] ?? ''}
                onChange={(e) => setFaults((f) => ({ ...f, [node]: e.target.value }))}
                className="bg-ink-deep border border-rule focus:border-copper outline-none px-2 py-1 app-micro text-bone"
              >
                <option value="">{m.faults_none()}</option>
                <option value="timeout">timeout</option>
                <option value="500">500</option>
                <option value="malformed">malformed</option>
              </select>
            </li>
          ))}
        </ul>
        <div className="flex flex-wrap gap-2 mt-3">
          {envs.map((env) => (
            <Btn
              key={env}
              size="sm"
              variant="ghost"
              disabled={busy}
              onClick={() => void runTest(env)}
            >
              <FlaskConical className="size-3.5" />
              {m.faults_run({ env })}
            </Btn>
          ))}
        </div>
      </section>
    </div>
  )
}

/** A value nobody should retype. */
function CopyLine({ value, muted }: { value: string; muted?: boolean }) {
  const [copied, setCopied] = useState(false)
  return (
    <button
      type="button"
      className={`app-data inline-flex items-start gap-2 text-left break-all hover:text-copper transition-colors ${
        muted ? 'text-bone-faint' : 'text-bone'
      }`}
      onClick={() => {
        void navigator.clipboard?.writeText(value)
        setCopied(true)
        setTimeout(() => setCopied(false), 1400)
      }}
    >
      {copied ? (
        <Check className="size-3.5 shrink-0 text-verdigris" />
      ) : (
        <Copy className="size-3.5 shrink-0 opacity-60" />
      )}
      {value}
    </button>
  )
}
