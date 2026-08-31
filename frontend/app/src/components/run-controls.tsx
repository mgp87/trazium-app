import { useRouter } from '@tanstack/react-router'
import { Ban, Pause, Play } from 'lucide-react'
import { useState } from 'react'
import { Btn } from '#/components/ui'
import { cancelRun, pauseRun, resumeRun } from '#/lib/api/client'
import type { Run } from '#/lib/api/types'
import { m } from '#/paraglide/messages'

/* The brake.

   Human-on-the-loop: somebody watches an agent work and can stop it without
   approving every step. Which means the controls belong here, on the run they
   are about, rather than behind a settings page — a person who has decided to
   stop something has already found the thing they want to stop.

   Nothing is killed. All three ask, and the engine stops at its next
   checkpoint: between steps, and inside an agent also between loop iterations.
   A run torn down mid-step is a run whose log says it was doing something it
   never finished.

   The reason is not optional and not a formality. It goes into the chain with
   the actor, which is what turns an intervention into evidence — and the
   person pressing the button is the only one who knows why. Resuming asks for
   nothing: letting work carry on requires no defence. */

type Asking = 'pause' | 'cancel' | null

export function RunControls({ run }: { run: Run }) {
  const router = useRouter()
  const [asking, setAsking] = useState<Asking>(null)
  const [reason, setReason] = useState('')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)

  const live = run.state === 'running' || run.state === 'waiting_approval'
  const paused = run.state === 'paused'
  if (!live && !paused) return null

  const act = async (fn: () => Promise<unknown>) => {
    setBusy(true)
    setError(null)
    try {
      await fn()
      setAsking(null)
      setReason('')
      await router.invalidate()
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setBusy(false)
    }
  }

  if (asking) {
    return (
      <form
        className="flex items-center gap-2 flex-wrap"
        onSubmit={(e) => {
          e.preventDefault()
          if (!reason.trim()) return
          void act(() =>
            asking === 'pause' ? pauseRun(run.id, reason) : cancelRun(run.id, reason),
          )
        }}
      >
        <input
          value={reason}
          onChange={(e) => setReason(e.target.value)}
          placeholder={m.run_reason_placeholder()}
          maxLength={200}
          // biome-ignore lint/a11y/noAutofocus: the control opened to be filled in, and the button that opened it is gone
          autoFocus
          aria-label={m.run_reason_label()}
          className="bg-ink-deep border border-rule focus:border-copper outline-none px-2 py-1 app-micro text-bone w-64 max-w-full"
        />
        <Btn
          size="sm"
          type="submit"
          variant={asking === 'pause' ? 'primary' : 'danger'}
          disabled={busy || !reason.trim()}
        >
          {asking === 'pause' ? m.run_pause() : m.run_kill()}
        </Btn>
        <Btn size="sm" variant="ghost" onClick={() => setAsking(null)} disabled={busy}>
          {m.common_cancel()}
        </Btn>
        {error && <span className="app-micro text-vermillion">{error}</span>}
      </form>
    )
  }

  return (
    <>
      {paused ? (
        <Btn
          size="sm"
          variant="primary"
          disabled={busy}
          onClick={() => act(() => resumeRun(run.id))}
        >
          <Play className="size-3.5" />
          {m.run_resume()}
        </Btn>
      ) : (
        <Btn size="sm" variant="ghost" onClick={() => setAsking('pause')}>
          <Pause className="size-3.5" />
          {m.run_pause()}
        </Btn>
      )}
      <Btn size="sm" variant="danger" onClick={() => setAsking('cancel')}>
        <Ban className="size-3.5" />
        {m.run_kill()}
      </Btn>
      {error && <span className="app-micro text-vermillion">{error}</span>}
    </>
  )
}
