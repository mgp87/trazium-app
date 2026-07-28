import { Link, createFileRoute } from '@tanstack/react-router'
import { listWorkflows } from '#/lib/api/client'
import { Empty, Hash, PageHeader, Table, Td, Th } from '#/components/ui'
import { count, relative } from '#/lib/format'
import { m } from '#/paraglide/messages'
import { getLocale } from '#/paraglide/runtime'
import type { Environment } from '#/lib/api/types'

const ENVS: Environment[] = ['prod', 'staging', 'dev']

export const Route = createFileRoute('/workflows/')({
  loader: async () => ({ workflows: await listWorkflows() }),
  component: Workflows,
})

function Workflows() {
  const { workflows } = Route.useLoaderData()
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
            {ENVS.map((env) => (
              <Th key={env}>{env}</Th>
            ))}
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
              {ENVS.map((env) => (
                <Td key={env}>
                  {wf.refs[env] ? (
                    <Hash value={wf.refs[env] as string} copyable={false} />
                  ) : (
                    <span className="text-bone-faint app-micro">{m.wf_not_deployed()}</span>
                  )}
                </Td>
              ))}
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
