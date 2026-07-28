import { Link, createFileRoute } from '@tanstack/react-router'
import { listEnvironments, listRefs, listWorkflows } from '#/lib/api/client'
import { PipelineStrip } from '#/components/environment-pipeline'
import { Empty, PageHeader, Table, Td, Th } from '#/components/ui'
import { count, relative } from '#/lib/format'
import { m } from '#/paraglide/messages'
import { getLocale } from '#/paraglide/runtime'

export const Route = createFileRoute('/workflows/')({
  loader: async () => {
    const workflows = await listWorkflows()
    return {
      workflows,
      environments: await listEnvironments(),
      // One pipeline per workflow, so the list can show how far each has gone
      // without a column per environment.
      refsBySlug: Object.fromEntries(
        await Promise.all(
          workflows.map(async (w) => [w.slug, await listRefs(w.slug)] as const),
        ),
      ),
    }
  },
  component: Workflows,
})

function Workflows() {
  const { workflows, environments, refsBySlug } = Route.useLoaderData()
  const locale = getLocale()

  if (workflows.length === 0) {
    return (
      <>
        <PageHeader title={m.wf_title()} subtitle={m.wf_subtitle()} />
        <Empty title={m.wf_empty()} hint={m.wf_empty_hint()} />
      </>
    )
  }

  return (
    <>
      <PageHeader title={m.wf_title()} subtitle={m.wf_subtitle()} />

      <Table>
        <thead>
          <tr>
            <Th>{m.common_workflow()}</Th>
            <Th>{m.wf_trigger()}</Th>
            <Th>{m.env_pipeline()}</Th>
            <Th className="text-right">{m.wf_runs24h()}</Th>
            <Th className="text-right">{m.wf_lastrun()}</Th>
            <Th className="text-right">{m.common_updated()}</Th>
          </tr>
        </thead>
        <tbody>
          {workflows.map((wf) => (
            <tr key={wf.slug} className="group transition-colors hover:bg-copper/5">
              <Td className="p-0 max-w-[380px] whitespace-normal">
                <Link
                  to="/workflows/$slug"
                  params={{ slug: wf.slug }}
                  className="block px-4 py-3"
                >
                  <span className="app-data text-copper group-hover:text-copper-bright transition-colors">
                    {wf.slug}
                  </span>
                  <span className="block text-bone-faint app-micro mt-1">{wf.description}</span>
                </Link>
              </Td>
              <Td className="text-bone-dim">{wf.trigger}</Td>
              <Td>
                <PipelineStrip
                  environments={environments}
                  refs={refsBySlug[wf.slug] ?? []}
                />
              </Td>
              <Td className="text-right">
                <span className="text-bone-dim">{count(wf.runs24h, locale)}</span>
                {wf.failures24h > 0 && (
                  <span className="text-vermillion ml-2">/ {wf.failures24h}</span>
                )}
              </Td>
              <Td className="text-right text-bone-faint">
                {wf.lastRunAt ? relative(wf.lastRunAt, locale) : '—'}
              </Td>
              <Td className="text-right text-bone-faint">
                {relative(wf.updatedAt, locale)} · {wf.updatedBy}
              </Td>
            </tr>
          ))}
        </tbody>
      </Table>
    </>
  )
}
