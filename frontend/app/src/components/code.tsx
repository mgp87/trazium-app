import { useMemo } from 'react'
import { highlightToHtml, normalizeLanguage } from '@tanstack/highlight'
import { cn } from '#/lib/utils'

/* Syntax highlighting for the artefacts the app shows: the YAML a user will
   commit, event payloads, and the source inside a code node.

   Highlighting is a reading aid, not decoration, so it stays inside the
   system's palette — copper for keys, bone for values, faint for punctuation
   and comments. The highlighter emits its own `pre`/`code` with `th-*` token
   classes; the colours are ours, mapped in styles.css. */
export function Code({
  code,
  lang,
  className,
}: {
  code: string
  lang?: string
  className?: string
}) {
  const html = useMemo(
    () => highlightToHtml(code, { lang: normalizeLanguage(lang) }),
    [code, lang],
  )

  return (
    <div
      className={cn('overflow-x-auto', className)}
      // Output of the highlighter, which escapes the input it is given.
      dangerouslySetInnerHTML={{ __html: html }}
    />
  )
}
