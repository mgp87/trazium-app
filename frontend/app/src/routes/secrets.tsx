import { createFileRoute, useRouter } from '@tanstack/react-router'
import { EyeOff, Plus } from 'lucide-react'
import { useState } from 'react'
import { Btn, Empty, Field, Input, Modal, PageHeader, Select, Table, Td, Th } from '#/components/ui'
import { createSecret, listSecrets } from '#/lib/api/client'
import { relative } from '#/lib/format'
import { m } from '#/paraglide/messages'
import { getLocale } from '#/paraglide/runtime'

export const Route = createFileRoute('/secrets')({
  loader: async () => ({ secrets: await listSecrets() }),
  component: Secrets,
})

function Secrets() {
  const { secrets } = Route.useLoaderData()
  const router = useRouter()
  const locale = getLocale()
  const [newOpen, setNewOpen] = useState(false)

  return (
    <>
      <PageHeader
        title={m.secrets_title()}
        subtitle={m.secrets_subtitle()}
        actions={
          <Btn variant="primary" size="sm" onClick={() => setNewOpen(true)}>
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

      <NewSecretDialog
        open={newOpen}
        onClose={() => setNewOpen(false)}
        onCreated={() => router.invalidate()}
      />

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

/* The value goes in and never comes back out, so the dialog says so before the
   field rather than after it. Nothing here reads an existing value: there is
   no endpoint that returns one. */
function NewSecretDialog({
  open,
  onClose,
  onCreated,
}: {
  open: boolean
  onClose: () => void
  onCreated: () => void
}) {
  const [name, setName] = useState('')
  const [kind, setKind] = useState<'secret' | 'credential'>('secret')
  const [provider, setProvider] = useState('')
  const [value, setValue] = useState('')
  const [error, setError] = useState<string | null>(null)

  return (
    <Modal
      open={open}
      onClose={onClose}
      title={m.secrets_new()}
      description={m.secrets_new_hint()}
      footer={
        <>
          <Btn size="sm" variant="quiet" onClick={onClose}>
            {m.common_cancel()}
          </Btn>
          <Btn
            size="sm"
            variant="primary"
            disabled={!name.trim() || !value.trim()}
            onClick={async () => {
              try {
                await createSecret({
                  name: name.trim(),
                  kind,
                  provider: kind === 'credential' ? provider.trim() || null : null,
                  value,
                })
                onCreated()
                onClose()
                setName('')
                setValue('')
                setError(null)
              } catch (e) {
                setError(e instanceof Error ? e.message : String(e))
              }
            }}
          >
            {m.common_create()}
          </Btn>
        </>
      }
    >
      <Field label={m.secrets_name()} error={error ?? undefined}>
        <Input
          value={name}
          onChange={(e) => setName(e.target.value)}
          spellCheck={false}
          placeholder="slack_bot_token"
          className="font-mono"
        />
      </Field>

      <Field label={m.secrets_kind()}>
        <Select
          value={kind}
          onChange={(e) => setKind(e.target.value as 'secret' | 'credential')}
          className="w-full normal-case tracking-normal"
        >
          <option value="secret">{m.secrets_kind_secret()}</option>
          <option value="credential">{m.secrets_kind_credential()}</option>
        </Select>
      </Field>

      {kind === 'credential' && (
        <Field label={m.secrets_provider()} hint={m.secrets_provider_hint()}>
          <Input value={provider} onChange={(e) => setProvider(e.target.value)} />
        </Field>
      )}

      <Field label={m.secrets_value()} hint={m.secrets_writeonly()}>
        <Input
          type="password"
          value={value}
          onChange={(e) => setValue(e.target.value)}
          autoComplete="off"
          spellCheck={false}
          className="font-mono"
        />
      </Field>
    </Modal>
  )
}
