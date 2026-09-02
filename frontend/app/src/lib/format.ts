/**
 * Relative time against the wall clock.
 *
 * `now` is a parameter so a test can pin it; nothing else passes one. It used
 * to be the fixture epoch, which made every "3 minutes ago" on the screen
 * relative to a day in July — right for demonstration data pinned there, and
 * silently wrong for a run that happened this morning.
 */
export function relative(iso: string, locale: string, now = Date.now()): string {
  const diff = Date.parse(iso) - now
  const rtf = new Intl.RelativeTimeFormat(locale, { numeric: 'auto' })
  const abs = Math.abs(diff)
  const min = 60_000
  if (abs < min) return rtf.format(Math.round(diff / 1000), 'second')
  if (abs < 60 * min) return rtf.format(Math.round(diff / min), 'minute')
  if (abs < 24 * 60 * min) return rtf.format(Math.round(diff / (60 * min)), 'hour')
  return rtf.format(Math.round(diff / (24 * 60 * min)), 'day')
}

export function absolute(iso: string, locale: string): string {
  return new Intl.DateTimeFormat(locale, {
    dateStyle: 'medium',
    timeStyle: 'medium',
    timeZone: 'UTC',
  }).format(new Date(iso))
}

/** Wall-clock duration, in the units an operator actually reads. */
export function duration(ms: number | null, locale = 'en'): string {
  if (ms === null) return '—'
  const nf = (value: number, digits = 0) =>
    new Intl.NumberFormat(locale === 'es' ? 'es-ES' : 'en-IE', {
      minimumFractionDigits: digits,
      maximumFractionDigits: digits,
    }).format(value)
  if (ms < 1000) return `${nf(ms)} ms`
  if (ms < 60_000) return `${nf(ms / 1000, 1)} s`
  const m = Math.floor(ms / 60_000)
  const s = Math.round((ms % 60_000) / 1000)
  return `${nf(m)} min ${String(s).padStart(2, '0')} s`
}

export function waiting(ms: number, locale: string): string {
  const h = Math.floor(ms / 3_600_000)
  if (h < 1) return `${Math.round(ms / 60_000)}m`
  if (h < 48) return `${h}h`
  return `${new Intl.NumberFormat(locale).format(Math.floor(h / 24))}d`
}

export function money(usd: number, locale: string): string {
  return new Intl.NumberFormat(locale, {
    style: 'currency',
    currency: 'USD',
    maximumFractionDigits: usd < 100 ? 2 : 0,
  }).format(usd)
}

export function count(n: number, locale: string): string {
  return new Intl.NumberFormat(locale).format(n)
}

export function bytes(n: number, locale: string): string {
  const nf = (value: number, digits: number) =>
    new Intl.NumberFormat(locale === 'es' ? 'es-ES' : 'en-IE', {
      minimumFractionDigits: digits,
      maximumFractionDigits: digits,
    }).format(value)
  if (n < 1024) return `${nf(n, 0)} B`
  if (n < 1024 * 1024) return `${nf(n / 1024, 1)} kB`
  return `${nf(n / (1024 * 1024), 1)} MB`
}
