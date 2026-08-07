import { createIsomorphicFn } from '@tanstack/react-start'
import { getCookie } from '@tanstack/react-start/server'
import { useSyncExternalStore } from 'react'

/* The project scope.

   Every list in the app is either "the whole organisation" or "one project",
   and the answer has to be the same on the overview, the runs table and the log
   — so it is one value, read by the seam rather than threaded through fifteen
   loaders as a prop.

   It is deliberately not a URL search param: it would have to be declared on
   every route, and a link pasted to a colleague would silently carry your
   scope into their session.

   It is a cookie, not localStorage, because the app is server-rendered: the
   server has to render the scoped lists on a full page load, and localStorage
   is the one place it cannot look. The localStorage version worked until the
   first scoped reload, where the server's unscoped HTML met the client's
   scoped data and React threw the whole tree away as a hydration mismatch. */

const KEY = 'trz_scope'

const readCookie = (raw: string | undefined | null): string | null => {
  const value = raw?.match(/(?:^|;\s*)trz_scope=([^;]+)/)?.[1]
  return value ? decodeURIComponent(value) : null
}

/* One read, two worlds: the request's cookie on the server, document.cookie in
   the browser. Loaders run in both and must agree. */
const readScope = createIsomorphicFn()
  .server((): string | null => {
    try {
      return getCookie(KEY) ?? null
    } catch {
      /* Outside a request context (build, prerender) there is no cookie jar
         and no scope. */
      return null
    }
  })
  .client((): string | null => readCookie(document.cookie))

/** `null` means every project — the organisation-wide view. Client cache;
 *  the server reads the request cookie directly on every call. */
let scope: string | null | undefined

const listeners = new Set<() => void>()

export function getProjectScope(): string | null {
  if (typeof document === 'undefined') return readScope()
  if (scope === undefined) scope = readScope()
  return scope
}

export function setProjectScope(next: string | null): void {
  if (getProjectScope() === next) return
  scope = next
  if (typeof document !== 'undefined') {
    // biome-ignore lint/suspicious/noDocumentCookie: cookieStore is async and Chromium-only; the scope must be readable synchronously on the very next navigation
    document.cookie = next
      ? `${KEY}=${encodeURIComponent(next)}; path=/; max-age=31536000; samesite=lax`
      : `${KEY}=; path=/; max-age=0; samesite=lax`
  }
  for (const listener of listeners) listener()
}

export function subscribeProjectScope(listener: () => void): () => void {
  listeners.add(listener)
  return () => {
    listeners.delete(listener)
  }
}

/**
 * The scope, as React state. The server snapshot is the same cookie the
 * loaders read, so the HTML a scoped reload streams down already matches what
 * the client will render.
 */
export function useProjectScope(): string | null {
  return useSyncExternalStore(subscribeProjectScope, getProjectScope, getProjectScope)
}
