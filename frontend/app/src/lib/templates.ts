import type { WorkflowDefinition } from './api/types'
import { fromYaml } from './canon'

/* Three workflows somebody can start from.

   Not a gallery. Three, each teaching one thing the product does that a person
   would not guess: that a branch is total, that a model call is evidence, and
   that a workflow can stop and wait for a person without holding anything.

   They are written as YAML rather than built as objects on purpose. This is
   the artefact a customer commits, so the first thing anybody sees of a
   workflow should be the thing they will later put in a repository — and a
   template that existed only as a canvas would be a template nobody could
   diff. */

export interface Template {
  slug: string
  name: () => string
  blurb: () => string
  /** What a reader learns from it, in the wizard's own words. */
  teaches: () => string
  yaml: string
}

/* The simplest thing that is still a workflow: something arrives, a decision
   is made, two paths exist. No credentials, no providers, nothing to set up —
   somebody can run this within a minute of arriving. */
const TRIAGE = `version: 1
name: triage
nodes:
  - id: inbound
    type: trigger.webhook

  - id: gate
    type: logic.branch
    config: { on: priority }

  - id: urgent
    type: logic.merge

  - id: normal
    type: logic.merge

  - id: recorded
    type: logic.merge

edges:
  - { from: inbound, to: gate }
  - { from: gate, to: urgent, when: high }
  - { from: gate, to: normal }
  - { from: urgent, to: recorded }
  - { from: normal, to: recorded }
`

/* A model call, with everything the log will record about it: which model was
   asked, what it cost, and what came back. Needs a credential, which is the
   point — this is the template that teaches BYOK. */
const SCREENING = `version: 1
name: screening
nodes:
  - id: inbound
    type: trigger.webhook

  - id: score
    type: model.llm
    config:
      provider: anthropic
      model: claude-sonnet-4-5
      credentials: "{{secrets.anthropic_key}}"
      system: You score candidates against a role brief.
      prompt: "Score {{ candidate.name }} for {{ role }}."
      max_tokens: 512
      schema:
        type: object
        required: [score, reason]
        properties:
          score: { type: number }
          reason: { type: string }

  - id: recorded
    type: logic.merge

edges:
  - { from: inbound, to: score }
  - { from: score, to: recorded }
`

/* The one that makes the product make sense: a run that stops, waits for a
   person, and carries their decision in the same chain as the step it answers.
   A parked run holds no slot, so this costs nothing while it waits. */
const APPROVAL = `version: 1
name: refunds
nodes:
  - id: inbound
    type: trigger.webhook

  - id: large
    type: logic.branch
    config:
      expression: input.amount > 500 ? "review" : "auto"

  - id: approve
    type: approval
    config:
      question: "Approve this refund?"
      timeout_minutes: 2880

  - id: issued
    type: logic.merge

  - id: refused
    type: logic.merge

edges:
  - { from: inbound, to: large }
  - { from: large, to: approve, when: review }
  - { from: large, to: issued }
  - { from: approve, to: issued, when: granted }
  - { from: approve, to: refused, when: denied }
`

export const TEMPLATES: Template[] = [
  {
    slug: 'triage',
    name: () => 'Triage',
    blurb: () => 'Something arrives, a value decides where it goes.',
    teaches: () =>
      'A branch is total: the edge with no label is the default, so nothing falls through a gap.',
    yaml: TRIAGE,
  },
  {
    slug: 'screening',
    name: () => 'Screening',
    blurb: () => 'One model call, with your own provider key.',
    teaches: () =>
      'The log records the model the provider actually returned, its tokens and its latency — not the model you asked for.',
    yaml: SCREENING,
  },
  {
    slug: 'refunds',
    name: () => 'Refunds',
    blurb: () => 'Above a threshold, a person decides.',
    teaches: () =>
      'A run waiting for a person holds no concurrency slot, and their decision lands in the same chain as the step it answers.',
    yaml: APPROVAL,
  },
]

/** A template as a definition. Parsed rather than stored twice. */
export function definitionOf(template: Template): WorkflowDefinition {
  return fromYaml(template.yaml)
}
