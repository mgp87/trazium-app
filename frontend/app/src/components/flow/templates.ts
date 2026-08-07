/* Starting shapes for a new workflow.

   A template is a definition, not a wizard: picking one drops a real graph on
   the canvas that the operator then edits. Nothing here is privileged — every
   node is one the palette already offers, so a template can always be rebuilt
   by hand. */

import type { DefNode, NodeKind, TriggerKind, WorkflowDefinition } from '#/lib/api/types'
import { m } from '#/paraglide/messages'
import { defaultConfig } from './node-kinds'

export interface Template {
  id: string
  label: () => string
  blurb: () => string
  trigger: TriggerKind
  build: (name: string) => WorkflowDefinition
}

const node = (
  id: string,
  kind: NodeKind,
  x: number,
  y: number,
  config: Record<string, unknown> = {},
): DefNode => ({
  id,
  kind,
  x,
  y,
  config: { ...defaultConfig(kind), ...config },
})

const edge = (source: string, target: string, label?: string) => ({
  id: `e_${source}__${target}__${label ?? 'out'}`,
  source,
  target,
  label,
})

export const TEMPLATES: Template[] = [
  {
    id: 'blank',
    label: m.tpl_blank,
    blurb: m.tpl_blank_blurb,
    trigger: 'manual',
    build: (name) => ({
      version: 1,
      name,
      nodes: [node('start', 'trigger.manual', 80, 160)],
      edges: [],
    }),
  },
  {
    id: 'webhook-agent',
    label: m.tpl_agent,
    blurb: m.tpl_agent_blurb,
    trigger: 'webhook',
    build: (name) => ({
      version: 1,
      name,
      nodes: [
        node('inbound', 'trigger.webhook', 0, 140, {
          path: '/hooks/inbound',
          hmac: true,
        }),
        node('enrich', 'connection.http', 260, 140),
        node('decide', 'model.agent', 520, 140),
        node('review', 'approval', 780, 140, {
          question: 'Approve this decision?',
        }),
        node('notify', 'connection.slack', 1040, 140),
      ],
      edges: [
        edge('inbound', 'enrich'),
        edge('enrich', 'decide'),
        edge('decide', 'review'),
        edge('review', 'notify'),
      ],
    }),
  },
  {
    id: 'scheduled-batch',
    label: m.tpl_batch,
    blurb: m.tpl_batch_blurb,
    trigger: 'cron',
    build: (name) => ({
      version: 1,
      name,
      nodes: [
        node('nightly', 'trigger.cron', 0, 140),
        node('load', 'connection.sql', 260, 140),
        node('each', 'logic.loop', 520, 140),
        node('transform', 'code.custom', 780, 140),
        node('publish', 'connection.sheets', 1040, 140),
      ],
      edges: [
        edge('nightly', 'load'),
        edge('load', 'each'),
        edge('each', 'transform'),
        edge('transform', 'publish'),
      ],
    }),
  },
  /* The CI shape is deliberately the same machinery as everything else: a
     pipeline calls the webhook, the suite runs, an assertion decides, and the
     result goes back to the commit. There is no separate "test runner" — a
     failing assert fails the run, and the run is what CI reads. */
  {
    id: 'ci-suite',
    label: m.tpl_ci,
    blurb: m.tpl_ci_blurb,
    trigger: 'webhook',
    build: (name) => ({
      version: 1,
      name,
      nodes: [
        node('pipeline', 'trigger.webhook', 0, 180, {
          path: '/hooks/ci',
          hmac: true,
        }),
        node('checkout', 'integration.github', 250, 180),
        node('suite', 'code.custom', 500, 180, {
          language: 'python',
          source: '# Replay the fixture set and return {"passed": n, "failed": n}\n',
        }),
        node('assert_green', 'validate.assert', 750, 180, {
          expression: 'suite.failed == 0',
          message: 'the suite reported failures',
        }),
        node('gate', 'logic.branch', 990, 180, {
          expression: 'suite.failed == 0',
        }),
        node('report_pass', 'integration.github', 1250, 60),
        node('report_fail', 'connection.slack', 1250, 300, {
          channel: '#ci-alerts',
        }),
      ],
      edges: [
        edge('pipeline', 'checkout'),
        edge('checkout', 'suite'),
        edge('suite', 'assert_green'),
        edge('assert_green', 'gate'),
        edge('gate', 'report_pass', 'true'),
        edge('gate', 'report_fail', 'false'),
      ],
    }),
  },
]
