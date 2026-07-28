/* Time ranges, in one place.

   Every list in the app answers "since when", and each screen inventing its
   own preset list is how two screens end up disagreeing about what "last week"
   means. A range resolves to a half-open [from, to) window so a row can never
   land in two adjacent buckets. */

export type RangeKey = '24h' | '3d' | '7d' | '30d' | 'all' | 'custom';

export const RANGE_KEYS: RangeKey[] = ['24h', '3d', '7d', '30d', 'all', 'custom'];

const SPANS: Partial<Record<RangeKey, number>> = {
  '24h': 24 * 3_600_000,
  '3d': 3 * 24 * 3_600_000,
  '7d': 7 * 24 * 3_600_000,
  '30d': 30 * 24 * 3_600_000,
};

export interface Window {
  fromMs: number;
  toMs: number;
}

/**
 * Resolve a range against a reference instant.
 *
 * `now` is passed in rather than read here: the fixtures are pinned to a fixed
 * epoch, and a screen that called Date.now() would filter every demo row out.
 * Custom bounds are dates from `<input type="date">`; the end date is inclusive
 * of its whole day, because that is what a person means by "to the 5th".
 */
export function resolveRange(
  key: RangeKey,
  now: number,
  custom?: { from?: string; to?: string },
): Window | null {
  if (key === 'all') return null;

  if (key === 'custom') {
    const fromMs = custom?.from ? Date.parse(`${custom.from}T00:00:00Z`) : Number.NEGATIVE_INFINITY;
    const toMs = custom?.to ? Date.parse(`${custom.to}T00:00:00Z`) + 86_400_000 : now;
    if (Number.isNaN(fromMs) || Number.isNaN(toMs)) return null;
    return { fromMs, toMs };
  }

  const span = SPANS[key];
  return span === undefined ? null : { fromMs: now - span, toMs: now };
}

/** True when an ISO timestamp falls inside the window. A null window passes. */
export function within(iso: string, window: Window | null): boolean {
  if (!window) return true;
  const at = Date.parse(iso);
  return at >= window.fromMs && at < window.toMs;
}
