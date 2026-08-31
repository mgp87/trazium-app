import { Disc } from 'lucide-react'
import { useState } from 'react'
import { Btn } from '#/components/ui'
import { saveCassette } from '#/lib/api/client'
import { m } from '#/paraglide/messages'

/* Record a run as a cassette.

   A cassette is this run's outputs, captured once, so the workflow can be
   replayed later without calling a model or an endpoint — a test fixture cut
   from something that really happened. Only a finished run has outputs to
   record, so this is offered on completed runs and nowhere else.

   It asks for a name inline rather than in a dialog. Somebody saving a cassette
   is looking at the run they want to keep; a modal would take them away from
   it to ask one short question. */
export function SaveCassette({ runId }: { runId: string }) {
  const [naming, setNaming] = useState(false)
  const [name, setName] = useState('')
  const [busy, setBusy] = useState(false)
  const [saved, setSaved] = useState(false)
  const [error, setError] = useState<string | null>(null)

  if (saved) {
    return <span className="app-micro text-verdigris self-center">{m.cassette_saved()}</span>
  }

  if (!naming) {
    return (
      <Btn size="sm" variant="ghost" onClick={() => setNaming(true)}>
        <Disc className="size-3.5" />
        {m.cassette_save()}
      </Btn>
    )
  }

  return (
    <form
      className="flex items-center gap-2"
      onSubmit={(e) => {
        e.preventDefault()
        if (!name.trim() || busy) return
        setBusy(true)
        setError(null)
        saveCassette(runId, name.trim())
          .then(() => setSaved(true))
          .catch((err) => setError(err instanceof Error ? err.message : String(err)))
          .finally(() => setBusy(false))
      }}
    >
      <input
        value={name}
        onChange={(e) => setName(e.target.value)}
        placeholder={m.cassette_name_placeholder()}
        maxLength={80}
        // biome-ignore lint/a11y/noAutofocus: the field opened to be filled in
        autoFocus
        className="bg-ink-deep border border-rule focus:border-copper outline-none px-2 py-1 app-micro text-bone w-48"
      />
      <Btn size="sm" type="submit" variant="ghost" disabled={busy || !name.trim()}>
        {m.cassette_save()}
      </Btn>
      {error && <span className="app-micro text-vermillion">{error}</span>}
    </form>
  )
}
