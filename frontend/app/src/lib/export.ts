/* Taking the numbers away.

   A dashboard whose figures cannot leave it is a dead end: the person who has
   to reconcile spend works in a spreadsheet, and the person who has to answer
   a regulator attaches a file. Both are served from the same rows the screen
   rendered, so what leaves is what was shown.

   CSV and JSON are produced in the browser from data already loaded — no
   round trip, no second query that could disagree with the first. Anything
   large enough to need a job (a full retention-window export) belongs to the
   API's export endpoint, not here. */

/** RFC 4180: quotes doubled, and any field containing a delimiter is quoted. */
function csvCell(value: unknown): string {
  if (value === null || value === undefined) return ''
  const s = String(value)
  return /[",\n\r]/.test(s) ? `"${s.replaceAll('"', '""')}"` : s
}

export type Column<T> = { key: string; get: (row: T) => unknown }

export function toCsv<T>(columns: Column<T>[], rows: T[]): string {
  const head = columns.map((c) => csvCell(c.key)).join(',')
  const body = rows.map((row) => columns.map((c) => csvCell(c.get(row))).join(','))
  /* CRLF because Excel still treats a bare LF as one long row in some locales. */
  return [head, ...body].join('\r\n')
}

function download(filename: string, mime: string, content: string) {
  const url = URL.createObjectURL(new Blob([content], { type: `${mime};charset=utf-8` }))
  const a = document.createElement('a')
  a.href = url
  a.download = filename
  a.click()
  /* Revoking immediately cancels the download in Safari, so it waits a tick. */
  setTimeout(() => URL.revokeObjectURL(url), 1000)
}

export function downloadCsv<T>(filename: string, columns: Column<T>[], rows: T[]) {
  download(filename, 'text/csv', toCsv(columns, rows))
}

export function downloadJson(filename: string, value: unknown) {
  download(filename, 'application/json', JSON.stringify(value, null, 2))
}

/** The definition as the file a user commits. Same bytes the YAML pane shows. */
export function downloadYaml(filename: string, yaml: string) {
  download(filename, 'application/yaml', yaml)
}

/** Read one picked file as text. The caller parses; this only does the I/O. */
export function readTextFile(accept: string): Promise<{ name: string; text: string } | null> {
  return new Promise((resolve) => {
    const input = document.createElement('input')
    input.type = 'file'
    input.accept = accept
    input.onchange = () => {
      const file = input.files?.[0]
      if (!file) return resolve(null)
      file.text().then((text) => resolve({ name: file.name, text }))
    }
    /* No cancel event fires reliably across browsers, so a dismissed picker
       simply never resolves — the promise is dropped with the handler. */
    input.click()
  })
}

/**
 * A filename that says what the file is without being opened: subject, range
 * and the instant it covers, which is the part people lose track of.
 */
export function exportName(subject: string, range: string, to: string, ext: string): string {
  const stamp = to.slice(0, 19).replaceAll(':', '').replace('T', '-')
  return `trazium-${subject}-${range}-${stamp}.${ext}`
}

/**
 * Read one picked image as a data URL, rejecting anything over `maxBytes`.
 *
 * The size check happens before the read, not after: a 40MB pick would
 * otherwise be decoded into memory and base64-expanded by a third before
 * anybody found out it was too big.
 */
export function readImageFile(
  maxBytes: number,
): Promise<{ name: string; dataUrl: string } | { error: 'too_large'; bytes: number } | null> {
  return new Promise((resolve) => {
    const input = document.createElement('input')
    input.type = 'file'
    input.accept = 'image/png,image/jpeg,image/webp,image/gif'
    input.onchange = () => {
      const file = input.files?.[0]
      if (!file) return resolve(null)
      if (file.size > maxBytes) return resolve({ error: 'too_large', bytes: file.size })
      const reader = new FileReader()
      reader.onload = () => resolve({ name: file.name, dataUrl: String(reader.result) })
      reader.onerror = () => resolve(null)
      reader.readAsDataURL(file)
    }
    input.click()
  })
}

/* Evidence, as a file in somebody's downloads folder.

   The bytes come back base64 from the server function that fetched them — a
   result has to serialise, and bytes do not — so they are decoded here and
   handed to the browser as a blob. `atob` rather than a library: it is the
   platform's own decoder and this is the only place that needs it. */
export function downloadBytes(filename: string, contentType: string, base64: string) {
  const binary = atob(base64)
  const bytes = new Uint8Array(binary.length)
  for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i)

  const url = URL.createObjectURL(new Blob([bytes], { type: contentType }))
  const a = document.createElement('a')
  a.href = url
  a.download = filename
  a.click()
  // Revoking immediately cancels the download in Safari, so it waits a tick.
  setTimeout(() => URL.revokeObjectURL(url), 1000)
}
