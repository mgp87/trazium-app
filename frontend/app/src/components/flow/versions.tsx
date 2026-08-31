import { Check, Download, GitCompare } from 'lucide-react'
import { useEffect, useState } from 'react'
import { DiffPane } from '#/components/flow/diff'
import { Btn, Hash } from '#/components/ui'
import { getDefinition } from '#/lib/api/client'
import type { Definition, WorkflowDefinition, WorkflowRef } from '#/lib/api/types'
import { toYaml } from '#/lib/canon'
import { downloadYaml } from '#/lib/export'
import { relative } from '#/lib/format'
import { cn } from '#/lib/utils'
import { m } from '#/paraglide/messages'
import { getLocale } from '#/paraglide/runtime'

/* Every version this workflow has had, and where each one is live.

   Version control without a version control system: a version is the hash of
   its own content, so pushing the same file twice is the same version and
   nothing here needs to know what a commit is. That is what makes it
   git-agnostic — not an integration with one host, but an artefact that any
   host stores and any diff tool reads.

   Which is also why the download button matters more than it looks. Somebody
   who builds a workflow here and puts the file in their repository ends up
   with exactly the version they built, because the hash is over the content
   and not over the route it took. */

export function VersionsPane({
  versions,
  refs,
  current,
  def,
  dirty,
  onOpen,
}: {
  versions: Definition[]
  refs: WorkflowRef[]
  /** The hash of what is on the canvas, saved or not. */
  current: string
  def: WorkflowDefinition
  /** The canvas has edits that are not a version yet. */
  dirty: boolean
  /** Load a stored version onto the canvas. */
  onOpen: (hash: string) => void
}) {
  const locale = getLocale()

  /* Comparing against the canvas rather than against a second stored version,
     because the question in front of a deploy button is "what am I about to
     change?" and the canvas is what is about to become a version. Two stored
     versions are still comparable — open one and compare the other against it.

     The content is fetched rather than held: the version list carries hashes
     and metadata, and pulling every definition to render a list nobody has
     asked to compare yet would be a page load spent on a maybe. */
  const [against, setAgainst] = useState<string | null>(null)
  const [base, setBase] = useState<WorkflowDefinition | null>(null)

  useEffect(() => {
    if (!against) {
      setBase(null)
      return
    }
    let live = true
    setBase(null)
    void getDefinition(against).then((stored) => {
      // The pane may have moved on while this was in flight.
      if (live) setBase(stored)
    })
    return () => {
      live = false
    }
  }, [against])

  /* Which environments point at which version. A version live somewhere is
     not a version somebody should replace without noticing. */
  const liveIn = new Map<string, string[]>()
  for (const ref of refs) {
    if (!ref.hash) continue
    liveIn.set(ref.hash, [...(liveIn.get(ref.hash) ?? []), ref.env])
  }

  return (
    <div className="flex flex-col min-h-0">
      <div className="flex items-baseline gap-4 px-4 py-3 border-b border-rule">
        <p className="app-label text-bone-faint">{m.editor_history()}</p>
        <span className="app-micro text-bone-faint">{versions.length}</span>
        <Btn
          size="sm"
          variant="ghost"
          className="ml-auto"
          onClick={() => downloadYaml(`${def.name}.yaml`, toYaml(def))}
        >
          <Download className="size-3.5" />
          {m.editor_download()}
        </Btn>
      </div>

      {against && (
        <DiffPane
          base={base}
          baseHash={against}
          current={def}
          currentHash={current}
          dirty={dirty}
          onClear={() => setAgainst(null)}
        />
      )}

      {versions.length === 0 ? (
        <p className="app-micro text-bone-faint px-4 py-6">{m.editor_history_empty()}</p>
      ) : (
        <ol className="overflow-auto">
          {versions.map((version) => {
            const live = liveIn.get(version.hash) ?? []
            const onCanvas = version.hash === current
            const comparing = against
            return (
              /* Two acts, so two controls. The row opens the version on the
                 canvas; the button beside it compares without disturbing what
                 you are looking at — somebody checking what a deploy changes
                 has not agreed to lose their unsaved work to find out. */
              <li
                key={version.hash}
                className={cn(
                  'group relative border-b border-rule transition-colors',
                  onCanvas ? 'bg-copper/6' : 'hover:bg-rule/40',
                  comparing === version.hash && 'bg-copper/10',
                )}
              >
                <button
                  type="button"
                  onClick={() => onOpen(version.hash)}
                  aria-current={onCanvas ? 'true' : undefined}
                  className="w-full text-left px-4 py-3"
                >
                  <span className="flex items-baseline gap-3 flex-wrap pr-24">
                    {/* On the canvas now, which is a different statement from
                        live somewhere — one is what you are looking at, the
                        other is what is running. */}
                    <Check
                      className={cn('size-3.5 shrink-0', onCanvas ? 'text-copper' : 'opacity-0')}
                      strokeWidth={2}
                    />
                    <Hash value={version.hash} tone={onCanvas ? 'copper' : 'default'} />
                    <span className="app-micro text-bone-faint ml-auto">
                      {relative(version.createdAt, locale)}
                    </span>
                  </span>

                  <span className="flex items-baseline gap-3 flex-wrap mt-1.5 pl-6">
                    <span className="app-micro text-bone-faint">{version.createdBy}</span>
                    {live.map((env) => (
                      <span key={env} className="app-micro text-verdigris">
                        {m.editor_history_live({ env })}
                      </span>
                    ))}
                  </span>
                </button>

                {/* Visible on hover and on keyboard focus, and always visible
                    for the version being compared — a control that vanishes
                    when you tab to it is a control keyboard users do not
                    have. */}
                <Btn
                  size="sm"
                  variant="ghost"
                  className={cn(
                    'absolute top-2 right-3 transition-opacity',
                    comparing === version.hash
                      ? 'text-copper'
                      : 'opacity-0 group-hover:opacity-100 focus-visible:opacity-100',
                  )}
                  aria-pressed={comparing === version.hash}
                  onClick={() => setAgainst(comparing === version.hash ? null : version.hash)}
                >
                  <GitCompare className="size-3.5" />
                  {m.editor_diff_compare()}
                </Btn>
              </li>
            )
          })}
        </ol>
      )}
    </div>
  )
}
