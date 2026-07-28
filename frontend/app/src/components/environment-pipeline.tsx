import { useState } from 'react'
import { ArrowRight, Check, Lock, Minus } from 'lucide-react'
import type { EnvironmentDef, WorkflowRef } from '#/lib/api/types'
import { Btn, Hash, Stamp } from './ui'
import { relative } from '#/lib/format'
import { cn } from '#/lib/utils'
import { m } from '#/paraglide/messages'
import { getLocale } from '#/paraglide/runtime'

/* A promotion ladder, not a column per environment.

   A customer with seven stages breaks any layout that gives each one a column,
   so the pipeline is a vertical register: one row per stage, in promotion
   order, each showing what it holds and how far behind it is. It reads the same
   at three stages and at twelve. */
export function EnvironmentPipeline({
  environments,
  refs,
  draftHash,
  dirty,
}: {
  environments: EnvironmentDef[]
  refs: WorkflowRef[]
  /** The hash the editor currently holds — the source of a promotion. */
  draftHash?: string
  dirty?: boolean
}) {
  const locale = getLocale()
  const [confirming, setConfirming] = useState<string | null>(null)
  const [reason, setReason] = useState('')

  const byEnv = new Map(refs.map((r) => [r.env, r]))
  const pipeline = environments
    .filter((e) => e.kind !== 'draft')
    .sort((a, b) => a.rank - b.rank)
  const draft = environments.find((e) => e.kind === 'draft')

  return (
    <div>
      {draft && (
        <div className="border-b border-copper-deep px-4 py-3">
          <p className="app-label text-copper">{m.env_source()}</p>
          <p className="flex items-center gap-3 mt-2 flex-wrap">
            <span className="text-bone">{draft.name}</span>
            {draftHash && <Hash value={draftHash} tone="copper" />}
            {dirty && <Stamp tone="wait">{m.editor_unsaved()}</Stamp>}
          </p>
          <p className="app-micro text-bone-faint mt-1.5 max-w-[46ch]">
            {m.env_draft_hint()}
          </p>
        </div>
      )}

      <ol>
        {pipeline.map((env, i) => {
          const ref = byEnv.get(env.slug)
          const deployed = Boolean(ref?.hash)
          const behind = ref?.behind ?? 0
          const isLast = i === pipeline.length - 1

          return (
            <li key={env.slug} className="relative border-b border-rule last:border-b-0">
              {/* The rail: a copper thread joining consecutive stages. */}
              {!isLast && (
                <span
                  className="absolute left-[23px] top-[38px] bottom-0 w-px bg-rule"
                  aria-hidden="true"
                />
              )}

              <div className="flex flex-wrap items-start gap-3 px-4 py-4">
                <span
                  className={cn(
                    'relative z-10 mt-0.5 size-4 shrink-0 border flex items-center justify-center',
                    deployed
                      ? behind === 0
                        ? 'border-verdigris bg-verdigris/20'
                        : 'border-copper bg-copper/20'
                      : 'border-rule bg-ink',
                  )}
                  aria-hidden="true"
                >
                  {deployed && behind === 0 && <Check className="size-2.5 text-verdigris" />}
                  {!deployed && <Minus className="size-2.5 text-bone-faint" />}
                </span>

                <div className="min-w-0 flex-1">
                  <p className="flex items-center gap-2 flex-wrap">
                    <span className="text-bone">{env.name}</span>
                    <span className="app-data text-bone-faint">{env.slug}</span>
                    {env.kind === 'protected' && (
                      <span
                        className="app-label inline-flex items-center gap-1 text-copper-deep"
                        title={m.env_protected_hint()}
                      >
                        <Lock className="size-3" />
                        {m.env_protected()}
                      </span>
                    )}
                  </p>

                  {deployed ? (
                    <>
                      <p className="flex items-center gap-3 mt-2 flex-wrap">
                        <Hash value={ref!.hash as string} />
                        {behind === 0 ? (
                          <Stamp tone="ok">{m.env_up_to_date()}</Stamp>
                        ) : (
                          <Stamp tone="wait">
                            {behind === 1
                              ? m.env_behind_one()
                              : m.env_behind({ count: String(behind) })}
                          </Stamp>
                        )}
                      </p>
                      {ref!.updatedAt && (
                        <p className="app-micro text-bone-faint mt-1.5">
                          {m.env_updated_by()} {ref!.updatedBy} ·{' '}
                          {relative(ref!.updatedAt, locale)}
                        </p>
                      )}
                    </>
                  ) : (
                    <p className="app-micro text-bone-faint mt-2">{m.env_not_deployed()}</p>
                  )}
                </div>

                <Btn
                  size="sm"
                  variant={behind > 0 || !deployed ? 'primary' : 'quiet'}
                  onClick={() => {
                    setConfirming(env.slug)
                    setReason('')
                  }}
                >
                  {m.env_promote()}
                  <ArrowRight className="size-3.5" />
                </Btn>
              </div>

              {/* Protected stages ask before the pointer moves; ordinary ones
                  still show what is about to happen, because a promotion is
                  recorded and cannot be taken back. */}
              {confirming === env.slug && (
                <div className="border-t border-copper-deep bg-copper/6 px-4 py-4">
                  <p className="text-bone">
                    {m.env_confirm_title({ env: env.name })}
                  </p>
                  <p className="app-micro text-bone-dim mt-2 max-w-[56ch]">
                    {m.env_confirm_body({
                      env: env.name,
                      hash: draftHash ?? '—',
                    })}
                  </p>

                  <label className="block mt-3">
                    <span className="app-label text-bone-faint">
                      {m.env_confirm_reason()}
                    </span>
                    <input
                      value={reason}
                      onChange={(e) => setReason(e.target.value)}
                      placeholder={m.env_confirm_reason_ph()}
                      className="mt-2 w-full bg-transparent text-bone border-0 border-b border-rule py-2 placeholder:text-bone-faint focus:outline-none focus:border-copper transition-colors"
                    />
                  </label>

                  <div className="flex flex-wrap gap-2 mt-4">
                    <Btn
                      variant="primary"
                      size="sm"
                      disabled={env.kind === 'protected' && reason.trim().length === 0}
                    >
                      {m.env_confirm_go()}
                    </Btn>
                    <Btn variant="quiet" size="sm" onClick={() => setConfirming(null)}>
                      {m.common_cancel()}
                    </Btn>
                  </div>
                </div>
              )}
            </li>
          )
        })}
      </ol>
    </div>
  )
}

/* The same pipeline as one line, for a table cell. Each stage is a segment:
   filled when it holds the newest definition, outlined when it is behind,
   hollow when nothing has been promoted there. */
export function PipelineStrip({
  environments,
  refs,
}: {
  environments: EnvironmentDef[]
  refs: WorkflowRef[]
}) {
  const byEnv = new Map(refs.map((r) => [r.env, r]))
  const pipeline = environments
    .filter((e) => e.kind !== 'draft')
    .sort((a, b) => a.rank - b.rank)

  const deployedCount = pipeline.filter((e) => byEnv.get(e.slug)?.hash).length

  return (
    <span className="inline-flex items-center gap-1" title={`${deployedCount}/${pipeline.length}`}>
      {pipeline.map((env) => {
        const ref = byEnv.get(env.slug)
        const deployed = Boolean(ref?.hash)
        const current = deployed && (ref?.behind ?? 0) === 0
        return (
          <span
            key={env.slug}
            title={`${env.name} — ${
              !deployed
                ? m.env_not_deployed()
                : current
                  ? m.env_up_to_date()
                  : (ref?.behind ?? 0) === 1
                    ? m.env_behind_one()
                    : m.env_behind({ count: String(ref?.behind ?? 0) })
            }`}
            className={cn(
              'h-3 w-1.5',
              current
                ? 'bg-verdigris'
                : deployed
                  ? 'bg-copper/50'
                  : 'border border-rule',
            )}
          />
        )
      })}
      <span className="app-micro text-bone-faint ml-1.5">
        {deployedCount}/{pipeline.length}
      </span>
    </span>
  )
}
