/* Self-check for the starter templates: `bun src/lib/templates.test.ts`.

   These are the first workflow most people will ever see, and the wizard
   pushes one the moment somebody presses a button. A template that does not
   validate is a new customer's first minute spent on an error message we
   wrote, so every claim the wizard makes about them is checked here: they
   parse, they validate, they hash, and each one actually contains the thing it
   says it teaches. */

import assert from 'node:assert/strict'
import { hashDefinition, toYaml, validate } from './canon'
import { definitionOf, TEMPLATES } from './templates'

assert.equal(TEMPLATES.length, 3, 'three, not a gallery')

/* The secrets an organisation would have on day one is none. Only the
   screening template names one, and the wizard is explicit that it needs a
   key — so it is the only one allowed to complain about a missing secret. */
const NO_SECRETS: string[] = []

for (const template of TEMPLATES) {
  const def = definitionOf(template)

  assert.ok(def.nodes.length >= 3, `${template.slug} is a workflow, not a node`)
  assert.equal(
    def.nodes.filter((n) => n.kind.startsWith('trigger.')).length,
    1,
    `${template.slug} has exactly one trigger`,
  )

  /* Every edge goes somewhere real. A dangling edge would draw a line to
     nothing and fail at the first run. */
  const ids = new Set(def.nodes.map((n) => n.id))
  for (const edge of def.edges) {
    assert.ok(ids.has(edge.source), `${template.slug}: ${edge.source} is a node`)
    assert.ok(ids.has(edge.target), `${template.slug}: ${edge.target} is a node`)
  }

  /* Nothing is stranded. A node no edge reaches never runs, which in a
     template is a promise that quietly does not happen. */
  for (const node of def.nodes) {
    if (node.kind.startsWith('trigger.')) continue
    assert.ok(
      def.edges.some((e) => e.target === node.id),
      `${template.slug}: nothing reaches ${node.id}`,
    )
  }

  const known = template.slug === 'screening' ? ['anthropic_key'] : NO_SECRETS
  assert.deepEqual(
    validate(def, known),
    [],
    `${template.slug} validates against the same rules the editor applies`,
  )

  // It has an identity, and rendering it back produces the same one.
  const hash = hashDefinition(def)
  assert.match(hash, /^[0-9a-f]{64}$/, `${template.slug} hashes`)
  assert.equal(
    hashDefinition(definitionOf({ ...template, yaml: toYaml(def) })),
    hash,
    `${template.slug} survives a round trip through the file it will be committed as`,
  )
}

/* And each one contains what the wizard says it teaches, because a card
   claiming something the file does not do is worse than no card. */

const triage = definitionOf(TEMPLATES[0])
assert.ok(
  triage.edges.some((e) => e.label) && triage.edges.some((e) => !e.label),
  'triage teaches that a branch is total: a labelled edge and an unlabelled default',
)

const screening = definitionOf(TEMPLATES[1])
const model = screening.nodes.find((n) => n.kind === 'model.llm')
assert.ok(model, 'screening teaches the model node')
assert.match(
  String(model.config.credentials ?? ''),
  /\{\{secrets\./,
  'and BYOK: it names a secret rather than holding one',
)

const refunds = definitionOf(TEMPLATES[2])
assert.ok(
  refunds.nodes.some((n) => n.kind === 'approval'),
  'refunds teaches that a run can wait for a person',
)
assert.ok(
  refunds.edges.some((e) => e.label === 'granted') &&
    refunds.edges.some((e) => e.label === 'denied'),
  'and that both answers are drawn, so neither is a surprise',
)

/* No template ships a secret value. The wizard pushes these, so anything in
   here reaches a chain — and a chain is append-only. */
for (const template of TEMPLATES) {
  const text = template.yaml
  for (const shaped of [/sk-[a-zA-Z0-9]{10,}/, /trz_[a-z]+_[a-zA-Z0-9]{6,}/]) {
    assert.ok(!shaped.test(text), `${template.slug} contains something shaped like a key`)
  }
}

console.log('templates: ok')
