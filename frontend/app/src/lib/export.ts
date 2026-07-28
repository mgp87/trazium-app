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
  if (value === null || value === undefined) return '';
  const s = String(value);
  return /[",\n\r]/.test(s) ? `"${s.replaceAll('"', '""')}"` : s;
}

export type Column<T> = { key: string; get: (row: T) => unknown };

export function toCsv<T>(columns: Column<T>[], rows: T[]): string {
  const head = columns.map((c) => csvCell(c.key)).join(',');
  const body = rows.map((row) => columns.map((c) => csvCell(c.get(row))).join(','));
  /* CRLF because Excel still treats a bare LF as one long row in some locales. */
  return [head, ...body].join('\r\n');
}

function download(filename: string, mime: string, content: string) {
  const url = URL.createObjectURL(new Blob([content], { type: `${mime};charset=utf-8` }));
  const a = document.createElement('a');
  a.href = url;
  a.download = filename;
  a.click();
  /* Revoking immediately cancels the download in Safari, so it waits a tick. */
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

export function downloadCsv<T>(filename: string, columns: Column<T>[], rows: T[]) {
  download(filename, 'text/csv', toCsv(columns, rows));
}

export function downloadJson(filename: string, value: unknown) {
  download(filename, 'application/json', JSON.stringify(value, null, 2));
}

/**
 * A filename that says what the file is without being opened: subject, range
 * and the instant it covers, which is the part people lose track of.
 */
export function exportName(subject: string, range: string, to: string, ext: string): string {
  const stamp = to.slice(0, 19).replaceAll(':', '').replace('T', '-');
  return `trazium-${subject}-${range}-${stamp}.${ext}`;
}
