import { Check, Download } from 'lucide-react'
import { Btn, Hash } from '#/components/ui'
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
  onOpen,
}: {
  versions: Definition[]
  refs: WorkflowRef[]
  /** The hash of what is on the canvas, saved or not. */
  current: string
  def: WorkflowDefinition
  /** Load a stored version onto the canvas. */
  onOpen: (hash: string) => void
}) {
  const locale = getLocale()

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

      {versions.length === 0 ? (
        <p className="app-micro text-bone-faint px-4 py-6">{m.editor_history_empty()}</p>
      ) : (
        <ol className="overflow-auto">
          {versions.map((version) => {
            const live = liveIn.get(version.hash) ?? []
            const onCanvas = version.hash === current
            return (
              <li key={version.hash}>
                <button
                  type="button"
                  onClick={() => onOpen(version.hash)}
                  aria-current={onCanvas ? 'true' : undefined}
                  className={cn(
                    'w-full text-left border-b border-rule px-4 py-3 transition-colors',
                    onCanvas ? 'bg-copper/6' : 'hover:bg-rule/40',
                  )}
                >
                  <span className="flex items-baseline gap-3 flex-wrap">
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
              </li>
            )
          })}
        </ol>
      )}
    </div>
  )
}
