/* Self-check for the route guard: `bun src/lib/guard.test.ts`.
   A guard that lets one path through by accident is the whole point of the
   guard, missed. */

import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { isPublic } from './guard'

/* Every route the app serves, read from the generated tree rather than typed
   out here. A page added tomorrow is checked tomorrow — a hand-written list
   passes forever while the one screen somebody forgot to think about sits
   outside it. */
const tree = readFileSync(new URL('../routeTree.gen.ts', import.meta.url), 'utf8')
const declared = [...tree.matchAll(/^ {2}'(\/[^']*)': typeof \w+$/gm)].map((m) => m[1])
const routes = [...new Set(declared)]
assert.ok(routes.length > 20, `the route tree parsed to ${routes.length} paths`)

/* The only pages reachable without a session, named exactly. Anything else in
   the tree has to be behind it — including whatever was added last week. */
const OPEN = new Set(['/signup', '/welcome'])

for (const path of routes) {
  const open = OPEN.has(path) || path.startsWith('/api/auth')
  assert.equal(
    isPublic(path),
    open,
    open
      ? `${path} must be reachable signed out`
      : `${path} must require a session — every table in this product is behind a tenant`,
  )
}

// And the handshake itself, which does its own checking.
for (const path of ['/api/auth/sign-in', '/api/auth/callback', '/api/auth/sign-out']) {
  assert.equal(isPublic(path), true, `${path} must be reachable signed out`)
}

// The same pages under a locale prefix are the same pages.
for (const path of ['/es/signup', '/es/welcome']) {
  assert.equal(isPublic(path), true, `${path} is the same route as its unprefixed form`)
}

// Everything the product actually does is behind the session.
for (const path of [
  '/',
  '/runs',
  '/runs/019402f1-0000-7000-8000-000000000000',
  '/workflows/screening',
  '/secrets',
  '/tokens',
  '/admin',
  '/projects/hiring/runs',
  '/es/runs',
]) {
  assert.equal(isPublic(path), false, `${path} must require a session`)
}

/* Prefix matching is per segment, not per character: a route that merely
   starts with the letters of a public one is not public. */
assert.equal(isPublic('/signups-report'), false)
assert.equal(isPublic('/welcome-back'), false)
assert.equal(isPublic('/api/v1/runs'), false, 'only the auth handshake is open')

console.log('guard: ok')
