import { useEffect, useMemo, useRef, useState } from 'react'
import { Code } from '#/components/code'
import type { WorkflowDefinition } from '#/lib/api/types'
import { fromYaml, toYaml } from '#/lib/canon'
import { cn } from '#/lib/utils'
import { m } from '#/paraglide/messages'

/* The file, and it is the same document as the canvas.

   Not an export of it. A workflow *is* a YAML file — that is what a version is
   addressed by, what a pipeline pushes, what somebody reviews in a pull
   request — and an editor whose canvas is the real thing with a text preview
   beside it teaches the opposite. So this pane is editable, and editing it
   moves the nodes.

   Two rules make that survivable:

   **Typing does not fight back.** Text is parsed on a pause, not per
   keystroke: a half-typed line is a parse error every time, and a canvas that
   flickered through those would be unusable. While the text is invalid the
   canvas simply keeps the last good document and the error sits under the
   editor, where it can be read.

   **The canvas does not overwrite what somebody is typing.** When the pane has
   focus, changes flow one way — text to graph. Dragging a node while typing in
   it is not a thing a person does, and guessing which side wins is how editors
   lose work. */

export function SourcePane({
  def,
  onChange,
  dirty,
  hash,
}: {
  def: WorkflowDefinition
  onChange: (next: WorkflowDefinition) => void
  dirty: boolean
  hash: string
}) {
  const rendered = useMemo(() => toYaml(def), [def])
  const [text, setText] = useState(rendered)
  const [error, setError] = useState<string | null>(null)
  const [editing, setEditing] = useState(false)
  const area = useRef<HTMLTextAreaElement>(null)

  /* The canvas moved, so the text follows — unless somebody is typing in it,
     in which case they own it until they leave. */
  useEffect(() => {
    if (!editing) {
      setText(rendered)
      setError(null)
    }
  }, [rendered, editing])

  /* Parsed on a pause. A half-written line is a parse error every time, and
     an editor that shouted on every keystroke would train people to ignore
     it. */
  useEffect(() => {
    if (!editing || text === rendered) return
    const settle = setTimeout(() => {
      try {
        const parsed = fromYaml(text)
        setError(null)
        onChange(parsed)
      } catch (e) {
        setError(e instanceof Error ? e.message : String(e))
      }
    }, 400)
    return () => clearTimeout(settle)
  }, [text, rendered, editing, onChange])

  const lines = text.split('\n').length

  return (
    <div className="flex flex-col min-h-0">
      <div className="flex flex-wrap items-baseline gap-x-4 gap-y-1 px-4 py-3 border-b border-rule">
        <p className="app-label text-bone-faint">{m.editor_source()}</p>
        <p className="app-micro text-bone-faint">
          {m.editor_source_lines({ lines: String(lines) })}
        </p>
        {/* The hash is the version's identity, and the same one the CLI
            prints for this file. Dirty means it is not any stored version
            yet — a state worth saying rather than implying. */}
        <p className="app-data ml-auto shrink-0">
          {dirty ? (
            <span className="text-bone-faint">{m.editor_unsaved()}</span>
          ) : (
            <span className="text-copper">{hash.slice(0, 12)}</span>
          )}
        </p>
      </div>

      <textarea
        ref={area}
        value={text}
        onChange={(e) => setText(e.target.value)}
        onFocus={() => setEditing(true)}
        onBlur={() => {
          setEditing(false)
          /* Leaving with unparseable text discards it rather than keeping a
             pane that disagrees with the canvas. The canvas is what was last
             valid, so this is a return to the last true thing rather than a
             loss of work somebody could not see anyway. */
          if (error) {
            setText(rendered)
            setError(null)
          }
        }}
        spellCheck={false}
        aria-label={m.editor_source()}
        aria-invalid={error !== null}
        className={cn(
          'flex-1 min-h-[40vh] resize-none bg-ink p-4 outline-none app-data text-bone-dim',
          'focus:text-bone leading-relaxed',
          error && 'border-l-2 border-vermillion',
        )}
      />

      {error ? (
        <p className="app-micro text-vermillion px-4 py-3 border-t border-vermillion/40 bg-vermillion/8">
          {error}
        </p>
      ) : (
        <p className="app-micro text-bone-faint px-4 py-3 border-t border-rule">
          {editing ? m.editor_source_live() : m.editor_source_hint()}
        </p>
      )}

      {/* What a pipeline would run, for the same file. The UI and the CLI are
          the same two acts against the same endpoints, and showing the
          commands is the cheapest way to say so. */}
      <details className="border-t border-rule">
        <summary className="app-micro text-bone-faint px-4 py-3 cursor-pointer hover:text-copper transition-colors">
          {m.editor_from_a_pipeline()}
        </summary>
        <div className="px-4 pb-4">
          <Code
            code={`trazium push ${def.name}.yaml\ntrazium promote ${def.name} --env prod --def ${def.name}.yaml`}
            lang="bash"
          />
          <p className="app-micro text-bone-faint mt-3 max-w-[60ch]">{m.editor_git_note()}</p>
        </div>
      </details>
    </div>
  )
}
