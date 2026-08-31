import { useRouter } from '@tanstack/react-router'
import { OctagonX, Plus, ShieldAlert, Trash2 } from 'lucide-react'
import { useState } from 'react'
import { Btn, PageHeader, Panel } from '#/components/ui'
import { addBoundary, disarmSwitch, engageSwitch, removeBoundary } from '#/lib/api/client'
import type { Boundary, DisarmChallenge, KillSwitch } from '#/lib/api/types'
import { relative } from '#/lib/format'
import { cn } from '#/lib/utils'
import { m } from '#/paraglide/messages'
import { getLocale } from '#/paraglide/runtime'

/* The command console.

   Two controls that answer different questions, on one page because the person
   who needs one usually needs to know about the other.

   A **kill-switch** is a person reacting: stop this, now, and keep it stopped.
   A **boundary** is a decision made in advance about what is never delegated —
   and the workflow does not get a vote.

   The emergency button is deliberately not styled as an emergency button. A
   red slab that fills the page is a red slab somebody presses by accident once
   and then stops trusting; what makes this safe is that it asks what to stop
   and why before it does anything, and that releasing it takes two steps. */

export function Command({
  switches,
  boundaries,
}: {
  switches: KillSwitch[]
  boundaries: Boundary[]
}) {
  const router = useRouter()
  const locale = getLocale()
  const live = switches.filter((s) => s.disarmedAt === null)
  const past = switches.filter((s) => s.disarmedAt !== null)

  return (
    <>
      <PageHeader title={m.command_title()} subtitle={m.command_subtitle()} />

      <Panel label={m.command_switches()} className="mb-6">
        {live.length === 0 ? (
          <Engage onDone={() => void router.invalidate()} />
        ) : (
          <ul className="space-y-4">
            {live.map((s) => (
              <li key={s.id}>
                <Release live={s} locale={locale} onDone={() => void router.invalidate()} />
              </li>
            ))}
          </ul>
        )}
      </Panel>

      <Panel label={m.command_boundaries()} className="mb-6">
        <p className="app-micro text-bone-faint max-w-[70ch] mb-4">{m.command_boundaries_lede()}</p>
        <Boundaries all={boundaries} onDone={() => void router.invalidate()} />
      </Panel>

      {/* Every activation, closed rather than deleted. A control nobody can
          audit is a control nobody should be asked to trust. */}
      {past.length > 0 && (
        <Panel label={m.command_history()}>
          <ul className="divide-y divide-rule">
            {past.map((s) => (
              <li key={s.id} className="py-3">
                <p className="app-data text-bone-dim">
                  {s.scope} {s.target ?? ''}
                  <span className="app-micro text-bone-faint ml-3">
                    {relative(s.engagedAt, locale)}
                  </span>
                </p>
                <p className="app-micro text-bone-faint mt-1">
                  {m.command_engaged_by({ who: s.engagedBy })} — {s.reason}
                </p>
                <p className="app-micro text-bone-faint">
                  {m.command_released_by({ who: s.disarmedBy ?? '' })} — {s.disarmReason ?? ''}
                </p>
              </li>
            ))}
          </ul>
        </Panel>
      )}
    </>
  )
}

/* -------------------------------------------------------------- engaging */

function Engage({ onDone }: { onDone: () => void }) {
  const [scope, setScope] = useState<'org' | 'env' | 'workflow'>('workflow')
  const [target, setTarget] = useState('')
  const [reason, setReason] = useState('')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)

  const ready = reason.trim() && (scope === 'org' || target.trim())

  return (
    <form
      className="grid gap-3 max-w-xl"
      onSubmit={(e) => {
        e.preventDefault()
        if (!ready || busy) return
        setBusy(true)
        setError(null)
        engageSwitch({ scope, target: scope === 'org' ? undefined : target.trim(), reason })
          .then(onDone)
          .catch((err) => setError(err instanceof Error ? err.message : String(err)))
          .finally(() => setBusy(false))
      }}
    >
      {/* Three scopes, shown as three, because the difference between them is
          orders of magnitude of blast radius and a dropdown hides that. */}
      <div className="flex gap-2 flex-wrap">
        {(['workflow', 'env', 'org'] as const).map((s) => (
          <button
            key={s}
            type="button"
            onClick={() => setScope(s)}
            aria-pressed={scope === s}
            className={cn(
              'app-label px-3 py-1.5 border transition-colors',
              scope === s
                ? s === 'org'
                  ? 'border-vermillion text-vermillion bg-vermillion/8'
                  : 'border-copper text-copper bg-copper/8'
                : 'border-rule text-bone-faint hover:border-copper-deep',
            )}
          >
            {s === 'org'
              ? m.command_scope_org()
              : s === 'env'
                ? m.command_scope_env()
                : m.command_scope_workflow()}
          </button>
        ))}
      </div>

      {scope !== 'org' && (
        <input
          value={target}
          onChange={(e) => setTarget(e.target.value)}
          placeholder={scope === 'env' ? m.command_target_env() : m.command_target_workflow()}
          className="bg-ink-deep border border-rule focus:border-copper outline-none px-3 py-2 app-data text-bone"
        />
      )}

      <input
        value={reason}
        onChange={(e) => setReason(e.target.value)}
        placeholder={m.command_reason_placeholder()}
        maxLength={200}
        className="bg-ink-deep border border-rule focus:border-copper outline-none px-3 py-2 text-bone"
      />
      <p className="app-micro text-bone-faint max-w-[62ch]">{m.command_engage_note()}</p>

      <div>
        <Btn type="submit" variant="danger" disabled={!ready || busy}>
          <OctagonX className="size-3.5" />
          {busy ? m.command_engaging() : m.command_engage()}
        </Btn>
      </div>
      {error && <p className="app-micro text-vermillion">{error}</p>}
    </form>
  )
}

/* ------------------------------------------------------------- releasing */

function Release({
  live,
  locale,
  onDone,
}: {
  live: KillSwitch
  locale: string
  onDone: () => void
}) {
  const [challenge, setChallenge] = useState<DisarmChallenge | null>(null)
  const [reason, setReason] = useState('')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)

  const run = (body: { token?: string; reason?: string }) => {
    setBusy(true)
    setError(null)
    disarmSwitch(live.id, body)
      .then((answer) => {
        if (answer.confirm) setChallenge(answer.confirm)
        else onDone()
      })
      .catch((err) => setError(err instanceof Error ? err.message : String(err)))
      .finally(() => setBusy(false))
  }

  return (
    <div className="border border-vermillion/50 bg-vermillion/6 p-4">
      <p className="app-data text-vermillion">
        {live.scope} {live.target ?? ''} — {m.command_stopped_now()}
      </p>
      <p className="text-bone-dim mt-1">{live.reason}</p>
      <p className="app-micro text-bone-faint mt-1">
        {m.command_engaged_by({ who: live.engagedBy })} · {relative(live.engagedAt, locale)}
        {live.stopped > 0 && ` · ${m.command_caught({ n: live.stopped })}`}
      </p>

      {/* Two steps, and the first one is a sentence rather than a spinner:
          somebody about to release this should read what they are releasing. */}
      {challenge ? (
        <form
          className="mt-4 grid gap-2 max-w-lg"
          onSubmit={(e) => {
            e.preventDefault()
            if (!reason.trim() || busy) return
            run({ token: challenge.token, reason })
          }}
        >
          <p className="app-micro text-bone-dim">
            {m.command_confirm_lede({ who: challenge.engagedBy, why: challenge.reason })}
          </p>
          <input
            value={reason}
            onChange={(e) => setReason(e.target.value)}
            placeholder={m.command_release_reason()}
            maxLength={200}
            // biome-ignore lint/a11y/noAutofocus: this is step two of a deliberate two-step flow the person just started
            autoFocus
            className="bg-ink-deep border border-rule focus:border-copper outline-none px-3 py-2 text-bone"
          />
          <p className="app-micro text-bone-faint">{m.command_release_note()}</p>
          <div>
            <Btn type="submit" variant="primary" disabled={!reason.trim() || busy}>
              {m.command_release_confirm()}
            </Btn>
          </div>
        </form>
      ) : (
        <div className="mt-4">
          <Btn variant="ghost" size="sm" disabled={busy} onClick={() => run({})}>
            {m.command_release()}
          </Btn>
        </div>
      )}
      {error && <p className="app-micro text-vermillion mt-2">{error}</p>}
    </div>
  )
}

/* ------------------------------------------------------------ boundaries */

function Boundaries({ all, onDone }: { all: Boundary[]; onDone: () => void }) {
  const [kind, setKind] = useState('')
  const [matches, setMatches] = useState('')
  const [reason, setReason] = useState('')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)

  return (
    <>
      {all.length > 0 && (
        <ul className="divide-y divide-rule mb-4">
          {all.map((b) => (
            <li key={b.id} className="py-3 flex items-baseline gap-3 flex-wrap">
              <ShieldAlert className="size-3.5 text-copper shrink-0 self-center" />
              <code className="app-data text-bone">{b.nodeKind}</code>
              {b.matches && <code className="app-micro text-copper">/{b.matches}/</code>}
              <span className="text-bone-dim min-w-0 flex-1">{b.reason}</span>
              <Btn
                size="sm"
                variant="ghost"
                onClick={() => {
                  void removeBoundary(b.id).then(onDone)
                }}
              >
                <Trash2 className="size-3.5" />
              </Btn>
            </li>
          ))}
        </ul>
      )}

      <form
        className="grid sm:grid-cols-[1fr_1fr_2fr_auto] gap-2 items-start"
        onSubmit={(e) => {
          e.preventDefault()
          if (!kind.trim() || !reason.trim() || busy) return
          setBusy(true)
          setError(null)
          addBoundary({
            nodeKind: kind.trim(),
            matches: matches.trim() || undefined,
            reason,
          })
            .then(() => {
              setKind('')
              setMatches('')
              setReason('')
              onDone()
            })
            .catch((err) => setError(err instanceof Error ? err.message : String(err)))
            .finally(() => setBusy(false))
        }}
      >
        <input
          value={kind}
          onChange={(e) => setKind(e.target.value)}
          placeholder={m.command_boundary_kind()}
          className="bg-ink-deep border border-rule focus:border-copper outline-none px-2 py-1.5 app-data text-bone"
        />
        <input
          value={matches}
          onChange={(e) => setMatches(e.target.value)}
          placeholder={m.command_boundary_matches()}
          className="bg-ink-deep border border-rule focus:border-copper outline-none px-2 py-1.5 app-data text-bone"
        />
        <input
          value={reason}
          onChange={(e) => setReason(e.target.value)}
          placeholder={m.command_boundary_reason()}
          className="bg-ink-deep border border-rule focus:border-copper outline-none px-2 py-1.5 text-bone"
        />
        <Btn type="submit" variant="quiet" disabled={!kind.trim() || !reason.trim() || busy}>
          <Plus className="size-3.5" />
          {m.common_add()}
        </Btn>
      </form>
      {error && <p className="app-micro text-vermillion mt-2">{error}</p>}
    </>
  )
}
