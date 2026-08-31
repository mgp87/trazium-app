/* Canonical form and content addressing, for the editor.

   The contract: YAML is the versionable source of truth that a user writes,
   reviews and commits. Internally it is always transformed — to JSON/JSONB in
   Postgres and to Rust structs in the core, for type safety. So the editor
   holds a typed object, canonicalises that object to JSON to derive the hash,
   and renders YAML as the artifact the user actually keeps in git.

   The real canonicaliser lives in the Rust core (crates/core) and hashes with
   BLAKE3; this is the browser-side twin the editor needs so it can show a
   definition's hash before pushing it — see docs/architecture.md. The rules
   below mirror the spec: keys sort, numbers normalise, strings are NFC, and no
   insignificant whitespace survives.

   Both sides hash the same bytes with the same algorithm, and
   packages/canon-vectors.json is replayed by this module's test and by
   crates/core's, so a drift fails in CI rather than in a deploy history. */

import { blake3 } from '@noble/hashes/blake3.js'
import { bytesToHex } from '@noble/hashes/utils.js'

import type { DefNode, WorkflowDefinition } from './api/types'

/* ---------------------------------------------------------------- canon */

/* The string is emitted directly rather than built as an object and handed to
   JSON.stringify: a JS object reorders integer-like keys ahead of the rest, no
   matter what order they were inserted in, so `{"10":…,"2":…}` would serialise
   here in an order the Rust core never produces. Writing the bytes ourselves
   keeps one sort rule — UTF-16 code unit, the same one crates/core applies. */
function write(value: unknown, out: string[]): void {
  if (value === null || value === undefined) {
    out.push('null')
    return
  }
  if (typeof value === 'string') {
    out.push(JSON.stringify(value.normalize('NFC')))
    return
  }
  if (typeof value === 'boolean') {
    out.push(String(value))
    return
  }
  if (typeof value === 'number') {
    if (!Number.isFinite(value)) throw new Error('non-finite number in definition')
    // 1.0, 1.00 and 1 are the same number and must serialise identically.
    out.push(String(Object.is(value, -0) ? 0 : value))
    return
  }
  if (Array.isArray(value)) {
    out.push('[')
    value.forEach((item, i) => {
      if (i > 0) out.push(',')
      write(item, out)
    })
    out.push(']')
    return
  }
  if (typeof value === 'object') {
    const entries = Object.entries(value as Record<string, unknown>)
      .filter(([, v]) => v !== undefined)
      // NFC first, then sort: normalising after the sort would order by a
      // spelling that never reaches the output.
      .map(([k, v]) => [k.normalize('NFC'), v] as const)
      .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))

    out.push('{')
    entries.forEach(([key, v], i) => {
      if (i > 0) {
        /* Two keys that differ only in normalisation are one key here, and
           there is no honest way to choose which value survives. */
        if (key === entries[i - 1][0]) throw new Error(`duplicate key after NFC: ${key}`)
        out.push(',')
      }
      out.push(JSON.stringify(key), ':')
      write(v, out)
    })
    out.push('}')
    return
  }
  throw new Error(`unserialisable value in definition: ${typeof value}`)
}

/** The canonical byte sequence a definition hashes over. */
export function canonicalise(def: WorkflowDefinition | unknown): string {
  const out: string[] = []
  write(def, out)
  return out.join('')
}

/* --------------------------------------------------------------- digest */

/* BLAKE3, the same hash crates/core computes, over the same canonical bytes —
   so the hash the editor shows for an unsaved definition is the def_hash the
   API will store when it is pushed, not an approximation of it. The browser has
   no native BLAKE3 (WebCrypto stops at SHA-2), hence the one dependency. */

/** The shape a definition hashes as: the file, not the canvas.

    The editor holds nodes as `{kind, x, y}` because that is what a canvas
    needs; the artifact a customer commits says `{type, position}`. The server
    parses the file and hashes what it parsed, so the browser has to hash the
    same thing or the definition pushed from the UI and the identical file
    pushed by curl would land as two versions.

    Node and edge order is not content — a step is not moved by moving its
    paragraph — so both are sorted, exactly as crates/core sorts them. Positions
    round to whole pixels, because that is what the YAML carries. */
function asFile(def: WorkflowDefinition): unknown {
  return {
    version: def.version,
    name: def.name,
    nodes: [...def.nodes]
      .sort((a, b) => (a.id < b.id ? -1 : a.id > b.id ? 1 : 0))
      .map((n) => ({
        id: n.id,
        type: n.kind,
        /* Omitted when nobody has said, rather than written as the origin. A
           file that leaves the drawing to the canvas is a different file from
           one that pins every node to (0, 0) — and if this filled the gap in,
           a hand-written definition would hash as the layout somebody else's
           browser happened to compute for it. */
        ...(n.x === undefined && n.y === undefined
          ? {}
          : { position: { x: Math.round(n.x ?? 0), y: Math.round(n.y ?? 0) } }),
        config: n.config ?? {},
      })),
    edges: [...def.edges]
      .map((e) =>
        e.label
          ? { from: e.source, to: e.target, when: e.label }
          : { from: e.source, to: e.target },
      )
      .sort((a, b) => {
        const key = (e: { from: string; to: string; when?: string }) =>
          `${e.from}\u0000${e.to}\u0000${e.when ?? ''}`
        return key(a) < key(b) ? -1 : key(a) > key(b) ? 1 : 0
      }),
  }
}

/** The file shape, read back into the object the canvas holds.

    The inverse of `asFile`, and the reason it lives here: both directions of
    the same mapping belong in one place, or they drift and a definition that
    made a round trip through the API stops hashing to what it hashed before. */
export function fromFile(file: unknown): WorkflowDefinition {
  const raw = file as {
    version?: number
    name?: string
    nodes?: Array<{
      id: string
      type: string
      position?: { x?: number; y?: number }
      config?: Record<string, unknown>
    }>
    edges?: Array<{ from: string; to: string; when?: string }>
  }

  return {
    version: 1,
    name: raw.name ?? '',
    nodes: (raw.nodes ?? []).map((n) => ({
      id: n.id,
      kind: n.type as DefNode['kind'],
      x: n.position?.x,
      y: n.position?.y,
      config: n.config ?? {},
    })),
    edges: (raw.edges ?? []).map((e) => ({
      id: `e_${e.from}__${e.to}__${e.when ?? 'out'}`,
      source: e.from,
      target: e.to,
      label: e.when,
    })),
  }
}

/** The content address of a definition: BLAKE3 over its canonical form, hex. */
export function hashDefinition(def: WorkflowDefinition): string {
  return bytesToHex(blake3(new TextEncoder().encode(canonicalise(asFile(def)))))
}

/** The elided form used wherever a full 64-character hash would not fit. */
export function shortHash(hash: string): string {
  return hash.length <= 9 ? hash : `${hash.slice(0, 4)}…${hash.slice(-4)}`
}

/* ----------------------------------------------------------------- yaml */

function scalar(v: unknown): string {
  if (v === null || v === undefined) return 'null'
  if (typeof v === 'boolean') return String(v)
  if (typeof v === 'number') return String(v)
  const s = String(v)
  // Quote anything that would otherwise reparse as another type or break the line.
  /* YAML 1.1 reads far more words as booleans than 1.2 does, and users type
     free text into most of these fields, so the reserved list is deliberately
     wide and case-insensitive. */
  const RESERVED = /^(y|n|yes|no|true|false|on|off|null|~)$/i
  return /^[A-Za-z_][\w./-]*$/.test(s) && !RESERVED.test(s) ? s : JSON.stringify(s)
}

/* Node config is the only nested structure the editor emits: scalars, flat
   arrays of scalars, and one level of nested map. Anything deeper would be a
   definition the canvas cannot express. */
function emitPair(
  obj: Record<string, unknown>,
  key: string,
  indent: number,
  lines: string[],
): void {
  const pad = '  '.repeat(indent)
  const v = obj[key]

  if (Array.isArray(v)) {
    if (v.length === 0) {
      lines.push(`${pad}${key}: []`)
      return
    }
    lines.push(`${pad}${key}:`)
    for (const item of v) lines.push(`${pad}  - ${scalar(item)}`)
    return
  }

  if (v !== null && typeof v === 'object') {
    lines.push(`${pad}${key}:`)
    const nested = v as Record<string, unknown>
    for (const k of Object.keys(nested).sort()) emitPair(nested, k, indent + 1, lines)
    return
  }

  lines.push(`${pad}${key}: ${scalar(v)}`)
}

/** Render a definition as the YAML a user would push with `trazium push`. */
export function toYaml(def: WorkflowDefinition): string {
  const lines: string[] = []
  lines.push(`version: ${def.version}`)
  lines.push(`name: ${scalar(def.name)}`)
  lines.push('nodes:')
  for (const n of [...def.nodes].sort((a, b) => a.id.localeCompare(b.id))) {
    lines.push(`  - id: ${scalar(n.id)}`)
    lines.push(`    type: ${scalar(n.kind)}`)
    if (n.x !== undefined || n.y !== undefined) {
      lines.push(`    position: { x: ${Math.round(n.x ?? 0)}, y: ${Math.round(n.y ?? 0)} }`)
    }
    const keys = Object.keys(n.config).sort()
    if (keys.length) {
      lines.push('    config:')
      for (const k of keys) emitPair(n.config, k, 3, lines)
    }
  }
  if (def.edges.length) {
    lines.push('edges:')
    for (const e of [...def.edges].sort((a, b) => a.id.localeCompare(b.id))) {
      const label = e.label ? `, when: ${scalar(e.label)}` : ''
      lines.push(`  - { from: ${scalar(e.source)}, to: ${scalar(e.target)}${label} }`)
    }
  }
  return lines.filter((l) => l !== '').join('\n')
}

/* ----------------------------------------------------------- validation */

export interface DefProblem {
  /** Message key in messages/*.json, so problems translate. */
  key:
    | 'editor_err_no_trigger'
    | 'editor_err_many_triggers'
    | 'editor_err_orphan'
    | 'editor_err_missing_secret'
  nodeId?: string
}

const SECRET_REF = /\{\{\s*secrets\.([A-Za-z0-9_]+)\s*\}\}/g

export function referencedSecrets(node: DefNode): string[] {
  const found = new Set<string>()
  /* Walk the whole config, not just its top-level strings. Several node kinds
     put secret references inside list items, and emitPair serialises those into
     the YAML — so missing them meant the editor reported "valid" and the push
     failed server-side. */
  const walk = (value: unknown): void => {
    if (typeof value === 'string') {
      for (const m of value.matchAll(SECRET_REF)) found.add(m[1])
      return
    }
    if (Array.isArray(value)) {
      for (const item of value) walk(item)
      return
    }
    if (value !== null && typeof value === 'object') {
      for (const item of Object.values(value)) walk(item)
    }
  }
  walk(node.config)
  return [...found]
}

/** Mirrors the checks the API runs before accepting a push. */
export function validate(def: WorkflowDefinition, knownSecrets: string[]): DefProblem[] {
  const problems: DefProblem[] = []
  const triggers = def.nodes.filter((n) => n.kind.startsWith('trigger.'))

  if (triggers.length === 0) problems.push({ key: 'editor_err_no_trigger' })
  if (triggers.length > 1) problems.push({ key: 'editor_err_many_triggers' })

  if (triggers.length >= 1) {
    /* Seed from every trigger. Seeding from triggers[0] made the orphan set
       depend on node array order, so an unrelated add could change which nodes
       were reported unreachable. */
    const reachable = new Set<string>(triggers.map((t) => t.id))
    let grew = true
    while (grew) {
      grew = false
      for (const e of def.edges) {
        if (reachable.has(e.source) && !reachable.has(e.target)) {
          reachable.add(e.target)
          grew = true
        }
      }
    }
    for (const n of def.nodes) {
      if (!reachable.has(n.id)) problems.push({ key: 'editor_err_orphan', nodeId: n.id })
    }
  }

  const known = new Set(knownSecrets)
  for (const n of def.nodes) {
    if (referencedSecrets(n).some((s) => !known.has(s))) {
      problems.push({ key: 'editor_err_missing_secret', nodeId: n.id })
    }
  }

  return problems
}

/* ------------------------------------------------------------ yaml (in)

   The inverse of toYaml, over exactly the subset toYaml emits: scalars, flat
   lists, and one level of nested map. This is not a general YAML reader and
   does not pretend to be — a file it cannot read is rejected loudly rather
   than half-parsed into a definition that hashes to something nobody meant.
   When the API exists, the server's parser is the authority and this becomes
   a client-side pre-check. */

class YamlError extends Error {}

function unscalar(raw: string): unknown {
  const s = raw.trim()
  if (s === '' || s === 'null' || s === '~') return null
  if (s === 'true') return true
  if (s === 'false') return false
  if (s.startsWith('"')) {
    try {
      return JSON.parse(s) as string
    } catch {
      throw new YamlError(`unreadable quoted string: ${s}`)
    }
  }
  if (/^-?\d+(\.\d+)?$/.test(s)) return Number(s)
  return s
}

const indentOf = (line: string) => line.length - line.trimStart().length

/** Split `key: rest` on the first colon that is not inside quotes. */
function splitPair(line: string): [string, string] {
  const trimmed = line.trim()
  const at = trimmed.startsWith('"')
    ? trimmed.indexOf(':', trimmed.indexOf('"', 1))
    : trimmed.indexOf(':')
  if (at === -1) throw new YamlError(`expected "key: value", got: ${trimmed}`)
  return [String(unscalar(trimmed.slice(0, at))), trimmed.slice(at + 1).trim()]
}

/** `{ a: 1, b: two }` — the only flow mapping toYaml emits. */
function parseFlowMap(raw: string): Record<string, unknown> {
  const body = raw.trim().replace(/^\{/, '').replace(/\}$/, '')
  const out: Record<string, unknown> = {}
  for (const part of body.split(',')) {
    if (!part.trim()) continue
    const [key, value] = splitPair(part)
    out[key] = unscalar(value)
  }
  return out
}

/** A block map at `indent`, consuming lines from `at`. Returns where it ended. */
function parseBlock(
  lines: string[],
  at: number,
  indent: number,
): [Record<string, unknown>, number] {
  const out: Record<string, unknown> = {}
  let i = at
  while (i < lines.length && indentOf(lines[i]) >= indent) {
    if (indentOf(lines[i]) > indent) throw new YamlError(`unexpected indent: ${lines[i]}`)
    const [key, value] = splitPair(lines[i])
    i++
    if (value !== '') {
      out[key] = value.startsWith('{') ? parseFlowMap(value) : unscalar(value)
      continue
    }
    // An empty value opens either a list or a nested map.
    const childIndent = i < lines.length ? indentOf(lines[i]) : indent
    if (childIndent <= indent) {
      out[key] = null
      continue
    }
    if (lines[i].trim().startsWith('- ')) {
      const items: unknown[] = []
      while (
        i < lines.length &&
        indentOf(lines[i]) === childIndent &&
        lines[i].trim().startsWith('- ')
      ) {
        items.push(unscalar(lines[i].trim().slice(2)))
        i++
      }
      out[key] = items
      continue
    }
    const [nested, next] = parseBlock(lines, i, childIndent)
    out[key] = nested
    i = next
  }
  return [out, i]
}

/**
 * Read back a definition this editor wrote. Throws on anything it does not
 * recognise, because a silently-dropped node is a definition that hashes
 * differently from the file the user believes they imported.
 */
export function fromYaml(text: string): WorkflowDefinition {
  const lines = text.split(/\r?\n/).filter((l) => l.trim() !== '' && !l.trim().startsWith('#'))

  const def: WorkflowDefinition = {
    version: 1,
    name: '',
    nodes: [],
    edges: [],
  }
  let i = 0

  while (i < lines.length) {
    if (indentOf(lines[i]) !== 0) throw new YamlError(`unexpected indent: ${lines[i]}`)
    const [key, value] = splitPair(lines[i])
    i++

    if (key === 'version') {
      if (Number(unscalar(value)) !== 1) throw new YamlError('unsupported definition version')
    } else if (key === 'name') {
      def.name = String(unscalar(value) ?? '')
    } else if (key === 'nodes') {
      while (i < lines.length && lines[i].trim().startsWith('- ')) {
        const itemIndent = indentOf(lines[i])
        // Re-indent the item so its first key sits level with the rest.
        const body = [' '.repeat(itemIndent + 2) + lines[i].trim().slice(2)]
        i++
        while (i < lines.length && indentOf(lines[i]) > itemIndent) {
          body.push(lines[i])
          i++
        }
        const [raw] = parseBlock(body, 0, itemIndent + 2)
        const position = (raw.position ?? {}) as Record<string, unknown>
        if (typeof raw.id !== 'string' || typeof raw.type !== 'string') {
          throw new YamlError('every node needs an id and a type')
        }
        def.nodes.push({
          id: raw.id,
          kind: raw.type as DefNode['kind'],
          /* `position:` absent stays absent. `position: { x: 3 }` with no y
             is a written position with a missing half, which is the origin on
             that axis — the author said something, just not everything. */
          ...(raw.position === undefined
            ? {}
            : { x: Number(position.x ?? 0), y: Number(position.y ?? 0) }),
          config: (raw.config ?? {}) as Record<string, unknown>,
        })
      }
    } else if (key === 'edges') {
      while (i < lines.length && lines[i].trim().startsWith('- ')) {
        const raw = parseFlowMap(lines[i].trim().slice(2))
        const source = String(raw.from ?? '')
        const target = String(raw.to ?? '')
        const label = raw.when === undefined ? undefined : String(raw.when)
        if (!source || !target) throw new YamlError('every edge needs a from and a to')
        def.edges.push({
          id: `e_${source}__${target}__${label ?? 'out'}`,
          source,
          target,
          label,
        })
        i++
      }
    } else {
      throw new YamlError(`unknown top-level key: ${key}`)
    }
  }

  if (def.nodes.length === 0) throw new YamlError('the file contains no nodes')
  return def
}
