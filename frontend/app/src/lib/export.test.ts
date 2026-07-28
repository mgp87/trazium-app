/* `bun src/lib/export.test.ts` — the escaping is the part that silently
   corrupts a spreadsheet, so it is the part that gets checked. */

import assert from 'node:assert/strict'
import { exportName, toCsv } from './export'

type Row = { name: string; cost: number }
const cols = [
  { key: 'name', get: (r: Row) => r.name },
  { key: 'cost', get: (r: Row) => r.cost },
]

assert.equal(toCsv(cols, []), 'name,cost')

assert.equal(
  toCsv(cols, [{ name: 'plain', cost: 1.5 }]),
  'name,cost\r\nplain,1.5',
)

/* A comma, a quote and a newline in one field: all three must survive as one
   cell, with the quote doubled per RFC 4180. */
const tricky = toCsv(cols, [{ name: 'a,b "c"\nd', cost: 0 }])
assert.equal(tricky, 'name,cost\r\n"a,b ""c""\nd",0')

/* Nulls become empty, not the string "null". */
assert.equal(
  toCsv([{ key: 'x', get: () => null }], [{}]),
  'x\r\n',
)

assert.equal(
  exportName('spend', '30d', '2026-07-28T14:00:00.000Z', 'csv'),
  'trazium-spend-30d-2026-07-28-140000.csv',
)

console.log('export: ok')
