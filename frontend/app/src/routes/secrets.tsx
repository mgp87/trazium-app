import { createFileRoute } from '@tanstack/react-router'
import { EyeOff, Plus } from 'lucide-react'
import { listSecrets } from '#/lib/api/client'
import { Btn, Empty, PageHeader, Table, Td, Th } from '#/components/ui'
import { relative } from '#/lib/format'
import { m } from '#/paraglide/messages'
import { getLocale } from '#/paraglide/runtime'

export const Route = createFileRoute('/secrets')({
  loader: async () => ({ secrets: await listSecrets() }),
  component: Secrets,
})

function Secrets() {
  const { secrets } = Route.useLoaderData()
  const locale = getLocale()

  return (
    <>
      <PageHeader
        title={m.secrets_title()}
        subtitle={m.secrets_subtitle()}
        actions={
          <Btn variant="primary" size="sm">
            <Plus className="size-3.5" />
            {m.secrets_new()}
          </Btn>
        }
      />

      {/* The absence of a reveal control is the feature, so it is stated. */}
      <p className="app-data text-bone-faint border-l border-copper-deep pl-4 mb-8 max-w-[76ch] flex gap-3">
        <EyeOff className="size-4 shrink-0 mt-0.5 text-copper" />
        {m.secrets_writeonly()}
      </p>

      {secrets.length === 0 ? (
        <Empty title={m.secrets_empty()} hint={m.secrets_empty_hint()} />
      ) : (
        <Table>
          <thead>
            <tr>
              <Th>{m.secrets_name()}</Th>
              <Th>{m.secrets_provider()}</Th>
              <Th>{m.secrets_referenced()}</Th>
              <Th className="text-right">{m.secrets_lastused()}</Th>
              <Th className="text-right">{m.common_updated()}</Th>
              <Th />
            </tr>
          </thead>
          <tbody>
            {secrets.map((s) => (
              <tr key={s.name} className="transition-colors hover:bg-copper/5">
                <Td>
                  <span className="text-bone">{s.name}</span>
                  <span className="block app-micro text-bone-faint mt-0.5">{s.kind}</span>
                </Td>
                <Td className="text-bone-dim">{s.provider ?? '—'}</Td>
                <Td className="whitespace-normal max-w-[320px]">
                  {s.referencedBy.length === 0 ? (
                    <span className="app-micro text-bone-faint">{m.secrets_unreferenced()}</span>
                  ) : (
                    <span className="flex flex-wrap gap-1.5">
                      {s.referencedBy.map((wf) => (
                        <span
                          key={wf}
                          className="app-micro text-bone-dim border border-rule px-1.5 py-0.5"
                        >
                          {wf}
                        </span>
                      ))}
                    </span>
                  )}
                </Td>
                <Td className="text-right text-bone-faint">
                  {s.lastUsedAt ? relative(s.lastUsedAt, locale) : m.common_never()}
                </Td>
                <Td className="text-right text-bone-faint">
                  {relative(s.updatedAt, locale)} · {s.updatedBy}
                </Td>
                <Td className="text-right">
                  <Btn variant="quiet" size="sm">
                    {m.secrets_rotate()}
                  </Btn>
                </Td>
              </tr>
            ))}
          </tbody>
        </Table>
      )}
    </>
  )
}
