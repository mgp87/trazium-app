import type { DefNode } from '#/lib/api/types'
import { cn } from '#/lib/utils'
import { m } from '#/paraglide/messages'
import { SPEC } from './node-kinds'

/* A node's configuration, read rather than parsed.

   The raw JSON is the honest artefact and stays available, but "what was this
   step set to" should not require anybody to read braces. Fields come out in
   the order the kind declares them, labelled the way the inspector labels them,
   so the same names appear whether you are editing a definition or reading a
   run that executed it.

   Keys the kind does not declare are still shown, under a separate heading:
   dropping them would hide config the definition really carries. */

export function ConfigList({ node, className }: { node: DefNode; className?: string }) {
  const spec = SPEC.get(node.kind)
  const declared = spec?.fields ?? []
  const declaredKeys = new Set(declared.map((f) => f.key))

  const rows = declared
    .map((field) => ({
      key: field.key,
      label: field.label,
      help: field.help,
      value: node.config[field.key],
    }))
    .filter((row) => !isEmpty(row.value))

  const extra = Object.keys(node.config)
    .filter((key) => !declaredKeys.has(key) && !isEmpty(node.config[key]))
    .map((key) => ({
      key,
      label: key,
      help: undefined,
      value: node.config[key],
    }))

  if (rows.length === 0 && extra.length === 0) {
    return <p className={cn('app-micro text-bone-faint', className)}>{m.config_empty()}</p>
  }

  return (
    <dl className={cn('grid gap-3', className)}>
      {[...rows, ...extra].map((row) => (
        <div
          key={row.key}
          className="grid gap-1 border-b border-rule pb-3 last:border-b-0 last:pb-0"
        >
          <dt className="app-label text-bone-faint">{row.label}</dt>
          <dd className="min-w-0">
            <Value value={row.value} />
            {row.help && (
              <span className="app-micro text-bone-faint block mt-1 max-w-[52ch]">{row.help}</span>
            )}
          </dd>
        </div>
      ))}
    </dl>
  )
}

function isEmpty(value: unknown): boolean {
  if (value === null || value === undefined || value === '') return true
  return Array.isArray(value) && value.length === 0
}

function Value({ value }: { value: unknown }) {
  if (typeof value === 'boolean') {
    return (
      <span className={value ? 'text-verdigris' : 'text-bone-faint'}>
        {value ? m.common_enabled() : m.common_disabled()}
      </span>
    )
  }

  if (Array.isArray(value)) {
    return (
      <span className="flex flex-wrap gap-1.5">
        {value.map((item) => (
          <span
            key={String(item)}
            className="app-data text-bone-dim border border-rule px-1.5 py-0.5"
          >
            {String(item)}
          </span>
        ))}
      </span>
    )
  }

  if (value !== null && typeof value === 'object') {
    return (
      <span className="app-data text-bone-dim whitespace-pre-wrap break-all">
        {JSON.stringify(value, null, 2)}
      </span>
    )
  }

  const text = String(value)
  /* A secret reference is the one value worth colouring: it tells the reader
     the step reaches for a credential without ever showing one. */
  const isSecret = /\{\{\s*secrets\./.test(text)

  return (
    <span
      className={cn(
        'app-data whitespace-pre-wrap break-words',
        isSecret ? 'text-copper' : 'text-bone',
      )}
    >
      {text}
    </span>
  )
}
