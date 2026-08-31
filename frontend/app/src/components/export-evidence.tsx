import { Download } from 'lucide-react'
import { useState } from 'react'
import { Btn } from '#/components/ui'
import { exportRun } from '#/lib/api/client'
import { downloadBytes } from '#/lib/export'
import { m } from '#/paraglide/messages'

/* Taking the evidence away.

   Two shapes, offered as two, because they are for two different people. The
   lines are for whoever is going to pipe this into jq or a log search; the
   bundle is for whoever is going to keep it. Collapsing them into one button
   would mean guessing which, and the guess is wrong half the time.

   Both are a plain download rather than a modal with options. Somebody
   exporting evidence is in the middle of doing something else. */
export function ExportEvidence({ id }: { id: string }) {
  const [busy, setBusy] = useState<'jsonl' | 'bundle' | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [open, setOpen] = useState(false)

  const take = (format: 'jsonl' | 'bundle') => {
    setBusy(format)
    setError(null)
    exportRun(id, format)
      .then(({ contentType, base64 }) => {
        downloadBytes(`trazium-${id}.${format === 'bundle' ? 'tar' : 'jsonl'}`, contentType, base64)
        setOpen(false)
      })
      .catch((e) => setError(e instanceof Error ? e.message : String(e)))
      .finally(() => setBusy(null))
  }

  if (!open) {
    return (
      <Btn size="sm" variant="ghost" onClick={() => setOpen(true)}>
        <Download className="size-3.5" />
        {m.run_export()}
      </Btn>
    )
  }

  return (
    <span className="flex items-center gap-2 flex-wrap">
      <Btn size="sm" variant="ghost" disabled={busy !== null} onClick={() => take('jsonl')}>
        {busy === 'jsonl' ? m.run_export_busy() : m.run_export_jsonl()}
      </Btn>
      <Btn size="sm" variant="ghost" disabled={busy !== null} onClick={() => take('bundle')}>
        {busy === 'bundle' ? m.run_export_busy() : m.run_export_bundle()}
      </Btn>
      {error && <span className="app-micro text-vermillion">{error}</span>}
    </span>
  )
}
