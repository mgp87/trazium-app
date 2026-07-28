import { useEffect, useState } from 'react'
import { Trash2 } from 'lucide-react'
import { Btn, Field, Input, Select } from '#/components/ui'
import { SPEC } from './node-kinds'
import type { DefNode, FieldSpec } from '#/lib/api/types'
import { m } from '#/paraglide/messages'
import { cn } from '#/lib/utils'

/* The inspector is driven by each kind's field list, so adding a node type
   never means writing a form. */
export function Inspector({
  node,
  knownSecrets,
  takenIds,
  onChange,
  onRename,
  onDelete,
  problem,
}: {
  node: DefNode | null
  knownSecrets: string[]
  /** Every other node's id, so a rename can be rejected before it commits. */
  takenIds: string[]
  onChange: (config: Record<string, unknown>) => void
  onRename: (id: string) => void
  onDelete: () => void
  problem?: string
}) {
  if (!node) {
    return (
      <div className="p-5">
        <p className="text-bone-faint max-w-[38ch]">{m.editor_no_selection()}</p>
      </div>
    )
  }

  const spec = SPEC.get(node.kind)
  const set = (key: string, value: unknown) => onChange({ ...node.config, [key]: value })

  return (
    <div className="p-5 grid gap-5">
      <div>
        <p className="app-label text-bone-faint">{m.editor_node_kind()}</p>
        <p className="text-bone mt-2">{spec?.label() ?? node.kind}</p>
        <p className="app-data text-bone-faint mt-1">{node.kind}</p>
        {spec && <p className="app-micro text-bone-dim mt-2 max-w-[44ch]">{spec.blurb()}</p>}
      </div>

      <NodeIdField node={node} takenIds={takenIds} onRename={onRename} />

      {problem && <p className="app-micro text-vermillion max-w-[44ch]">{problem}</p>}

      {spec?.fields.map((field) => (
        <FieldControl
          key={`${node.id}:${field.key}`}
          field={field}
          value={node.config[field.key]}
          language={
            field.languageKey ? String(node.config[field.languageKey] ?? '') : undefined
          }
          knownSecrets={knownSecrets}
          onChange={(v) => set(field.key, v)}
        />
      ))}

      <Btn variant="danger" size="sm" onClick={onDelete} className="justify-self-start">
        <Trash2 className="size-3.5" />
        {m.editor_delete_node()}
      </Btn>
    </div>
  )
}

/* The id is edited locally and committed on blur or Enter. Renaming on every
   keystroke rewrote every edge once per character, moved the hash six times
   for a six-letter name, and made the field impossible to clear — an empty
   intermediate value was rejected and the input snapped back. */
function NodeIdField({
  node,
  takenIds,
  onRename,
}: {
  node: DefNode
  takenIds: string[]
  onRename: (id: string) => void
}) {
  const [draft, setDraft] = useState(node.id)
  useEffect(() => setDraft(node.id), [node.id])

  const trimmed = draft.trim()
  const duplicate = trimmed !== node.id && takenIds.includes(trimmed)
  const empty = trimmed.length === 0
  const invalid = empty || duplicate

  const commit = () => {
    if (invalid) return setDraft(node.id)
    if (trimmed !== node.id) onRename(trimmed)
  }

  return (
    <Field
      label={m.editor_node_id()}
      error={duplicate ? m.editor_err_duplicate_id() : empty ? m.editor_err_empty_id() : undefined}
    >
      <Input
        value={draft}
        onChange={(e) => setDraft(e.target.value)}
        onBlur={commit}
        onKeyDown={(e) => {
          if (e.key === 'Enter') {
            e.preventDefault()
            e.currentTarget.blur()
          } else if (e.key === 'Escape') {
            setDraft(node.id)
            e.currentTarget.blur()
          }
        }}
        spellCheck={false}
        aria-invalid={invalid}
        className="font-mono text-[0.8125rem]"
      />
    </Field>
  )
}

function FieldControl({
  field,
  value,
  language,
  knownSecrets,
  onChange,
}: {
  field: FieldSpec
  value: unknown
  language?: string
  knownSecrets: string[]
  onChange: (v: unknown) => void
}) {
  const mono = 'font-mono text-[0.8125rem]'

  switch (field.type) {
    case 'boolean':
      return (
        <label className="flex items-start gap-3 cursor-pointer">
          <input
            type="checkbox"
            checked={Boolean(value)}
            onChange={(e) => onChange(e.target.checked)}
            className="size-4 accent-copper mt-0.5"
          />
          <span>
            <span className="app-label text-bone-faint block">{field.label}</span>
            {field.help && (
              <span className="app-micro text-bone-faint block mt-1 max-w-[42ch]">
                {field.help}
              </span>
            )}
          </span>
        </label>
      )

    case 'select':
      return (
        <Field label={field.label} hint={field.help}>
          <Select
            value={String(value ?? '')}
            onChange={(e) => onChange(e.target.value)}
            className="w-full normal-case tracking-normal text-[0.8125rem] font-mono"
          >
            {field.options?.map((o) => (
              <option key={o} value={o}>
                {o}
              </option>
            ))}
          </Select>
        </Field>
      )

    case 'number':
      return (
        <Field label={field.label} hint={field.help}>
          <Input
            type="number"
            value={Number(value ?? 0)}
            onChange={(e) => onChange(Number(e.target.value))}
            className={mono}
          />
        </Field>
      )

    case 'list':
      return (
        <Field label={field.label} hint={field.help}>
          <Input
            value={Array.isArray(value) ? value.join(', ') : ''}
            onChange={(e) =>
              onChange(
                e.target.value
                  .split(',')
                  .map((s) => s.trim())
                  .filter(Boolean),
              )
            }
            className={mono}
          />
        </Field>
      )

    case 'secret':
      return (
        <Field
          label={field.label}
          hint={field.help ?? m.secrets_writeonly()}
        >
          <Input
            list={`secrets-${field.key}`}
            value={String(value ?? '')}
            placeholder="{{secrets.name}}"
            onChange={(e) => onChange(e.target.value)}
            className={mono}
          />
          {/* Native datalist: the browser already does this well. */}
          <datalist id={`secrets-${field.key}`}>
            {knownSecrets.map((s) => (
              <option key={s} value={`{{secrets.${s}}}`} />
            ))}
          </datalist>
        </Field>
      )

    case 'textarea':
    case 'code':
      return (
        <Field label={field.label} hint={field.help}>
          {field.type === 'code' && language && (
            <span className="app-micro text-copper block mb-1.5">{language}</span>
          )}
          <textarea
            value={String(value ?? '')}
            onChange={(e) => onChange(e.target.value)}
            spellCheck={false}
            rows={field.type === 'code' ? 8 : 3}
            placeholder={field.placeholder}
            className={cn(
              'w-full bg-ink text-bone border border-rule p-3 resize-y',
              'placeholder:text-bone-faint focus:outline-none focus:border-copper transition-colors',
              mono,
            )}
          />
        </Field>
      )

    default:
      return (
        <Field label={field.label} hint={field.help}>
          <Input
            value={String(value ?? '')}
            placeholder={field.placeholder}
            onChange={(e) => onChange(e.target.value)}
            spellCheck={false}
            className={mono}
          />
        </Field>
      )
  }
}
