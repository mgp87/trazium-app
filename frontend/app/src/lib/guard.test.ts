/* Self-check for the route guard: `bun src/lib/guard.test.ts`.
   A guard that lets one path through by accident is the whole point of the
   guard, missed. */

import assert from 'node:assert/strict'
import { isPublic } from './guard'

// The pages somebody with no session — or no organisation — has to reach.
for (const path of ['/signup', '/welcome', '/api/auth/sign-in', '/api/auth/callback']) {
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
