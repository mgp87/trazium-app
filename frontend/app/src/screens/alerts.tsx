import { Link, useRouter } from '@tanstack/react-router'
import { AlertTriangle, BellRing, Plus } from 'lucide-react'
import { useState } from 'react'
import {
  Btn,
  Empty,
  Field,
  Input,
  Modal,
  PageHeader,
  Select,
  Stamp,
  Table,
  Td,
  Th,
} from '#/components/ui'
import {
  acknowledgeAlert,
  createAlertRule,
  listAlertEvents,
  listAlertRules,
  listEnvironments,
  listWorkflows,
  type Scope,
  setAlertRuleEnabled,
} from '#/lib/api/client'
import type { AlertChannel, AlertEvent, AlertMetric } from '#/lib/api/types'
import { relative } from '#/lib/format'
import { useSpace } from '#/lib/space'
import { cn } from '#/lib/utils'
import { m } from '#/paraglide/messages'
import { getLocale } from '#/paraglide/runtime'

/* The vocabulary is the evaluator's, not a second one invented for the screen:
   a label somebody reads here has to be the metric the API refuses or accepts
   by name. There is no entry for money — nothing knows what a model costs. */
const METRIC_LABEL: Record<AlertMetric, () => string> = {
  failure_rate: m.alerts_metric_failure_rate,
  divergences: m.alerts_metric_divergences,
  run_duration_p95: m.alerts_metric_run_duration_p95,
  queue_depth: m.alerts_metric_queue_depth,
  approvals_waiting: m.alerts_metric_approvals_waiting,
}

const SEVERITY_LABEL: Record<AlertEvent['severity'], () => string> = {
  critical: m.alerts_severity_critical,
  warning: m.alerts_severity_warning,
  info: m.alerts_severity_info,
}

const SEVERITY_TONE: Record<AlertEvent['severity'], 'bad' | 'wait' | 'neutral'> = {
  critical: 'bad',
  warning: 'wait',
  info: 'neutral',
}

const CHANNELS: AlertChannel[] = ['slack', 'email', 'webhook']

export async function loadAlerts(scope: Scope) {
  return {
    rules: await listAlertRules(scope),
    events: await listAlertEvents(),
    workflows: await listWorkflows(scope),
    environments: await listEnvironments(),
  }
}

export function AlertsScreen({
  rules,
  events,
  workflows,
  environments,
}: Awaited<ReturnType<typeof loadAlerts>>) {
  const space = useSpace()
  const router = useRouter()
  const locale = getLocale()
  const [newOpen, setNewOpen] = useState(false)

  const unacked = events.filter((e) => !e.acknowledgedBy).length

  const newButton = (
    <Btn variant="primary" size="sm" onClick={() => setNewOpen(true)}>
      <Plus className="size-3.5" />
      {m.alerts_new()}
    </Btn>
  )

  return (
    <>
      <PageHeader
        title={m.alerts_title()}
        subtitle={m.alerts_subtitle()}
        actions={
          <>
            {unacked > 0 && (
              <Stamp tone="bad">
                <BellRing className="size-3" />
                {m.alerts_unacked({ count: String(unacked) })}
              </Stamp>
            )}
            {newButton}
          </>
        }
      />

      {/* ------------------------------------------------------ firings */}
      <section className="mb-10">
        <h2 className="app-label text-bone-faint pb-3 border-b border-copper-deep mb-4">
          {m.alerts_history()}
        </h2>

        {events.length === 0 ? (
          <p className="text-bone-dim max-w-[68ch]">{m.alerts_history_empty()}</p>
        ) : (
          <ul className="border border-rule">
            {events.map((event) => (
              <li
                key={event.id}
                className={cn(
                  'border-b border-rule last:border-b-0 px-4 py-4 flex flex-wrap items-start gap-x-4 gap-y-2',
                  event.acknowledgedBy && 'opacity-55',
                )}
              >
                <Stamp tone={SEVERITY_TONE[event.severity]}>
                  {event.severity === 'critical' && <AlertTriangle className="size-3" />}
                  {SEVERITY_LABEL[event.severity]()}
                </Stamp>

                <span className="min-w-0 flex-1 basis-full sm:basis-auto">
                  <span className="block text-bone">{event.message}</span>
                  <span className="app-micro text-bone-faint block mt-1">
                    {event.ruleName} · {relative(event.firedAt, locale)}
                    {event.acknowledgedBy && ` · ${m.alerts_acked({ who: event.acknowledgedBy })}`}
                  </span>
                </span>

                {event.runId && (
                  <Link
                    to={space.runDetail(event.runId).to}
                    params={space.runDetail(event.runId).params as never}
                    className="app-label text-copper hover:text-copper-bright transition-colors shrink-0"
                  >
                    {m.common_run()}
                  </Link>
                )}

                {!event.acknowledgedBy && (
                  <Btn
                    variant="quiet"
                    size="sm"
                    onClick={async () => {
                      await acknowledgeAlert(event.id)
                      router.invalidate()
                    }}
                  >
                    {m.alerts_ack()}
                  </Btn>
                )}
              </li>
            ))}
          </ul>
        )}
      </section>

      {/* -------------------------------------------------------- rules */}
      <section>
        <h2 className="app-label text-bone-faint pb-3 border-b border-copper-deep mb-1">
          {m.alerts_rules()}
        </h2>

        {rules.length === 0 ? (
          <Empty title={m.alerts_empty()} hint={m.alerts_empty_hint()} action={newButton} />
        ) : (
          <Table>
            <thead>
              <tr>
                <Th>{m.common_name()}</Th>
                <Th>{m.alerts_metric()}</Th>
                <Th>{m.alerts_scope()}</Th>
                <Th>{m.alerts_channel()}</Th>
                <Th className="text-right">{m.alerts_fired()}</Th>
                <Th className="text-right" />
              </tr>
            </thead>
            <tbody>
              {rules.map((rule) => (
                <tr
                  key={rule.id}
                  className={cn(
                    'transition-colors hover:bg-copper/5',
                    !rule.enabled && 'opacity-50',
                  )}
                >
                  <Td className="whitespace-normal max-w-[280px]">
                    <span className="text-bone font-sans">{rule.name}</span>
                    <span className="block app-micro text-bone-faint mt-0.5">
                      {'> '}
                      {rule.threshold} ·{' '}
                      {m.alerts_window_minutes({
                        count: String(rule.windowMinutes),
                      })}
                    </span>
                  </Td>
                  <Td className="text-bone-dim">{METRIC_LABEL[rule.metric]()}</Td>
                  <Td className="whitespace-normal max-w-[240px] text-bone-faint">
                    {rule.workflows.length === 0 && rule.environments.length === 0
                      ? m.alerts_scope_all()
                      : [...rule.workflows, ...rule.environments].join(', ')}
                  </Td>
                  <Td className="text-bone-dim">
                    {rule.channel}
                    <span className="block app-micro text-bone-faint mt-0.5 truncate max-w-[200px]">
                      {rule.target}
                    </span>
                  </Td>
                  <Td className="text-right text-bone-faint">
                    {rule.lastFiredAt
                      ? `${rule.firedCount} · ${relative(rule.lastFiredAt, locale)}`
                      : m.alerts_fired_never()}
                  </Td>
                  <Td className="text-right">
                    <Btn
                      variant="quiet"
                      size="sm"
                      onClick={async () => {
                        await setAlertRuleEnabled(rule.id, !rule.enabled)
                        router.invalidate()
                      }}
                    >
                      {rule.enabled ? m.common_disable() : m.common_enable()}
                    </Btn>
                  </Td>
                </tr>
              ))}
            </tbody>
          </Table>
        )}
      </section>

      <NewAlertDialog
        open={newOpen}
        workflows={workflows.map((w) => ({ slug: w.slug, name: w.name }))}
        environments={environments
          .filter((e) => e.kind !== 'draft')
          .map((e) => ({ slug: e.slug, name: e.name }))}
        onClose={() => setNewOpen(false)}
        onCreated={() => router.invalidate()}
      />
    </>
  )
}

function NewAlertDialog({
  open,
  workflows,
  environments,
  onClose,
  onCreated,
}: {
  open: boolean
  workflows: { slug: string; name: string }[]
  environments: { slug: string; name: string }[]
  onClose: () => void
  onCreated: () => void
}) {
  const [name, setName] = useState('')
  const [metric, setMetric] = useState<AlertMetric>('divergences')
  const [threshold, setThreshold] = useState(0)
  const [windowMinutes, setWindowMinutes] = useState(60)
  const [channel, setChannel] = useState<AlertChannel>('slack')
  const [target, setTarget] = useState('')
  const [workflow, setWorkflow] = useState('')
  const [environment, setEnvironment] = useState('')

  return (
    <Modal
      open={open}
      onClose={onClose}
      title={m.alerts_new()}
      description={m.alerts_subtitle()}
      footer={
        <>
          <Btn size="sm" variant="quiet" onClick={onClose}>
            {m.common_cancel()}
          </Btn>
          <Btn
            size="sm"
            variant="primary"
            disabled={!name.trim() || !target.trim()}
            onClick={async () => {
              await createAlertRule({
                name,
                metric,
                threshold,
                windowMinutes,
                workflows: workflow ? [workflow] : [],
                environments: environment ? [environment] : [],
                channel,
                target,
              })
              onCreated()
              onClose()
              setName('')
              setTarget('')
            }}
          >
            {m.common_create()}
          </Btn>
        </>
      }
    >
      <Field label={m.common_name()}>
        <Input value={name} onChange={(e) => setName(e.target.value)} />
      </Field>

      <Field label={m.alerts_metric()}>
        <Select
          value={metric}
          onChange={(e) => setMetric(e.target.value as AlertMetric)}
          className="w-full normal-case tracking-normal"
        >
          {(Object.keys(METRIC_LABEL) as AlertMetric[]).map((key) => (
            <option key={key} value={key}>
              {METRIC_LABEL[key]()}
            </option>
          ))}
        </Select>
      </Field>

      <div className="grid grid-cols-2 gap-5">
        <Field label={m.alerts_threshold()}>
          <Input
            type="number"
            value={threshold}
            onChange={(e) => setThreshold(Number(e.target.value))}
          />
        </Field>
        <Field
          label={m.alerts_window()}
          hint={m.alerts_window_minutes({ count: String(windowMinutes) })}
        >
          <Input
            type="number"
            min={1}
            value={windowMinutes}
            onChange={(e) => setWindowMinutes(Number(e.target.value))}
          />
        </Field>
      </div>

      <div className="grid grid-cols-2 gap-5">
        <Field label={m.common_workflow()}>
          <Select
            value={workflow}
            onChange={(e) => setWorkflow(e.target.value)}
            className="w-full normal-case tracking-normal"
          >
            <option value="">{m.common_all()}</option>
            {workflows.map((w) => (
              <option key={w.slug} value={w.slug}>
                {w.name}
              </option>
            ))}
          </Select>
        </Field>
        <Field label={m.common_environment()}>
          <Select
            value={environment}
            onChange={(e) => setEnvironment(e.target.value)}
            className="w-full normal-case tracking-normal"
          >
            <option value="">{m.common_all()}</option>
            {environments.map((e) => (
              <option key={e.slug} value={e.slug}>
                {e.name}
              </option>
            ))}
          </Select>
        </Field>
      </div>

      <Field label={m.alerts_channel()}>
        <Select
          value={channel}
          onChange={(e) => setChannel(e.target.value as AlertChannel)}
          className="w-full normal-case tracking-normal"
        >
          {CHANNELS.map((c) => (
            <option key={c} value={c}>
              {c}
            </option>
          ))}
        </Select>
      </Field>

      <Field label={m.alerts_target()} hint={m.alerts_target_hint()}>
        <Input value={target} onChange={(e) => setTarget(e.target.value)} />
      </Field>
    </Modal>
  )
}
