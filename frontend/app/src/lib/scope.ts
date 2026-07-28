import { useSyncExternalStore } from 'react';

/* The project scope.

   Every list in the app is either "the whole organisation" or "one project",
   and the answer has to be the same on the overview, the runs table and the log
   — so it is one value, read by the seam rather than threaded through fifteen
   loaders as a prop.

   It is deliberately not a URL search param: it would have to be declared on
   every route, and a link pasted to a colleague would silently carry your
   scope into their session. It lives in module state, mirrored to
   localStorage, and the router is invalidated when it changes.

   The server always renders 'all'. The stored value is applied in an effect
   after mount, so the first client render matches the server's and hydration
   stays quiet. */

const KEY = 'trazium:project-scope';

/** `null` means every project — the organisation-wide view. */
let scope: string | null = null;

const listeners = new Set<() => void>();

export function getProjectScope(): string | null {
  return scope;
}

export function setProjectScope(next: string | null): void {
  if (scope === next) return;
  scope = next;
  if (typeof window !== 'undefined') {
    if (next) window.localStorage.setItem(KEY, next);
    else window.localStorage.removeItem(KEY);
  }
  for (const listener of listeners) listener();
}

/** Read the persisted scope. Client only; returns false when nothing changed. */
export function restoreProjectScope(): boolean {
  if (typeof window === 'undefined') return false;
  const stored = window.localStorage.getItem(KEY);
  if (!stored || stored === scope) return false;
  scope = stored;
  return true;
}

export function subscribeProjectScope(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

/**
 * The scope, as React state. Server-rendered as `null` to match the first
 * client render; the switcher's own effect restores the stored value and
 * invalidates the router, which re-renders everything reading this.
 */
export function useProjectScope(): string | null {
  return useSyncExternalStore(
    subscribeProjectScope,
    getProjectScope,
    () => null,
  );
}
