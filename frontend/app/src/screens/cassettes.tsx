import { Disc } from 'lucide-react'
import { PageHeader, Panel } from '#/components/ui'
import type { Cassette } from '#/lib/api/types'
import { relative } from '#/lib/format'
import { m } from '#/paraglide/messages'
import { getLocale } from '#/paraglide/runtime'

/* The recordings, grouped by workflow.

   A cassette belongs to a workflow — it is that workflow's outputs, captured —
   so the list reads as "what can I replay for this workflow", which is the
   question somebody writing a test asks. */
export function Cassettes({ cassettes }: { cassettes: Cassette[] }) {
  const locale = getLocale()
  const byWorkflow = new Map<string, Cassette[]>()
  for (const c of cassettes) {
    byWorkflow.set(c.workflowSlug, [...(byWorkflow.get(c.workflowSlug) ?? []), c])
  }

  return (
    <>
      <PageHeader title={m.cassettes_title()} subtitle={m.cassettes_subtitle()} />

      {cassettes.length === 0 ? (
        <p className="app-micro text-bone-faint">{m.cassettes_empty()}</p>
      ) : (
        <div className="space-y-6">
          {[...byWorkflow.entries()].map(([workflow, list]) => (
            <Panel key={workflow} label={workflow}>
              <ul className="divide-y divide-rule">
                {list.map((c) => (
                  <li key={c.id} className="py-3 flex items-baseline gap-3 flex-wrap">
                    <Disc className="size-3.5 text-copper shrink-0 self-center" />
                    <span className="app-data text-bone">{c.name}</span>
                    <span className="app-micro text-bone-faint">
                      {m.cassettes_entries({ n: c.entries })}
                    </span>
                    <code className="app-micro text-bone-faint">
                      {m.cassettes_from()} {c.sourceRun.slice(0, 12)}
                    </code>
                    <span className="app-micro text-bone-faint ml-auto">
                      {c.createdBy} · {relative(c.createdAt, locale)}
                    </span>
                  </li>
                ))}
              </ul>
            </Panel>
          ))}
        </div>
      )}
    </>
  )
}
