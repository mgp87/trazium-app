import { Link, useRouter } from '@tanstack/react-router'
import { Plus } from 'lucide-react'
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
  createSchedule,
  listEnvironments,
  listSchedules,
  listWorkflows,
  type Scope,
  setScheduleEnabled,
} from '#/lib/api/client'
import { relative } from '#/lib/format'
import { useSpace } from '#/lib/space'
import { cn } from '#/lib/utils'
import { m } from '#/paraglide/messages'
import { getLocale } from '#/paraglide/runtime'

/* The zone list is short on purpose: a schedule that runs "at 02:00" needs to
   say whose 02:00, and a full IANA picker is a list nobody reads. Anything
   missing is a one-line addition. */
const ZONES = ['UTC', 'Europe/Madrid', 'Europe/London', 'America/New_York', 'Asia/Singapore']

export async function loadSchedules(scope: Scope) {
  return {
    schedules: await listSchedules(scope),
    workflows: await listWorkflows(scope),
    environments: await listEnvironments(),
  }
}

export function SchedulesScreen({
  schedules,
  workflows,
  environments,
}: Awaited<ReturnType<typeof loadSchedules>>) {
  const space = useSpace()
  const router = useRouter()
  const locale = getLocale()
  const [newOpen, setNewOpen] = useState(false)

  const newButton = (
    <Btn variant="primary" size="sm" onClick={() => setNewOpen(true)}>
      <Plus className="size-3.5" />
      {m.sched_new()}
    </Btn>
  )

  return (
    <>
      <PageHeader title={m.sched_title()} subtitle={m.sched_subtitle()} actions={newButton} />

      {schedules.length === 0 ? (
        <Empty title={m.sched_empty()} hint={m.sched_empty_hint()} action={newButton} />
      ) : (
        <Table>
          <thead>
            <tr>
              <Th>{m.common_workflow()}</Th>
              <Th>{m.sched_cron()}</Th>
              <Th>{m.common_environment()}</Th>
              <Th className="text-right">{m.sched_last()}</Th>
              <Th className="text-right">{m.sched_next()}</Th>
              <Th className="text-right" />
            </tr>
          </thead>
          <tbody>
            {schedules.map((schedule) => (
              <tr
                key={schedule.id}
                className={cn(
                  'transition-colors hover:bg-copper/5',
                  !schedule.enabled && 'opacity-50',
                )}
              >
                <Td className="p-0 whitespace-normal max-w-[300px]">
                  <Link
                    to={space.workflow(schedule.workflow).to}
                    params={space.workflow(schedule.workflow).params as never}
                    className="block px-4 py-3"
                  >
                    <span className="text-copper">{schedule.workflowName}</span>
                    <span className="block app-micro text-bone-faint mt-0.5">
                      {schedule.createdBy}
                    </span>
                  </Link>
                </Td>
                <Td>
                  <span className="text-bone">{schedule.cron}</span>
                  <span className="block app-micro text-bone-faint mt-0.5">
                    {schedule.timezone}
                  </span>
                </Td>
                <Td className="text-bone-dim">{schedule.env}</Td>
                <Td className="text-right text-bone-faint">
                  {schedule.lastRunAt ? relative(schedule.lastRunAt, locale) : m.common_never()}
                </Td>
                <Td className="text-right">
                  {schedule.enabled ? (
                    <span className="text-bone-dim">{relative(schedule.nextRunAt, locale)}</span>
                  ) : (
                    <Stamp tone="neutral">{m.sched_paused()}</Stamp>
                  )}
                </Td>
                <Td className="text-right">
                  <Btn
                    variant="quiet"
                    size="sm"
                    onClick={async () => {
                      await setScheduleEnabled(schedule.id, !schedule.enabled)
                      router.invalidate()
                    }}
                  >
                    {schedule.enabled ? m.common_disable() : m.common_enable()}
                  </Btn>
                </Td>
              </tr>
            ))}
          </tbody>
        </Table>
      )}

      <NewScheduleDialog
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

function NewScheduleDialog({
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
  const [workflow, setWorkflow] = useState(workflows[0]?.slug ?? '')
  const [env, setEnv] = useState(environments[environments.length - 1]?.slug ?? '')
  const [cron, setCron] = useState('0 2 * * *')
  const [timezone, setTimezone] = useState('UTC')

  /* Five whitespace-separated fields. The API validates properly; this only
     stops an obviously wrong string reaching it. */
  const cronLooksRight = cron.trim().split(/\s+/).length === 5

  return (
    <Modal
      open={open}
      onClose={onClose}
      title={m.sched_new()}
      description={m.sched_subtitle()}
      footer={
        <>
          <Btn size="sm" variant="quiet" onClick={onClose}>
            {m.common_cancel()}
          </Btn>
          <Btn
            size="sm"
            variant="primary"
            disabled={!workflow || !cronLooksRight}
            onClick={async () => {
              await createSchedule({
                workflow,
                env,
                cron: cron.trim(),
                timezone,
              })
              onCreated()
              onClose()
            }}
          >
            {m.common_create()}
          </Btn>
        </>
      }
    >
      <Field label={m.common_workflow()}>
        <Select
          value={workflow}
          onChange={(e) => setWorkflow(e.target.value)}
          className="w-full normal-case tracking-normal"
        >
          {workflows.map((w) => (
            <option key={w.slug} value={w.slug}>
              {w.name}
            </option>
          ))}
        </Select>
      </Field>

      <Field label={m.common_environment()}>
        <Select
          value={env}
          onChange={(e) => setEnv(e.target.value)}
          className="w-full normal-case tracking-normal"
        >
          {environments.map((e) => (
            <option key={e.slug} value={e.slug}>
              {e.name}
            </option>
          ))}
        </Select>
      </Field>

      <Field
        label={m.sched_cron()}
        hint={m.sched_cron_hint()}
        error={cronLooksRight ? undefined : m.sched_cron_hint()}
      >
        <Input
          value={cron}
          onChange={(e) => setCron(e.target.value)}
          spellCheck={false}
          className="font-mono"
        />
      </Field>

      <Field label={m.sched_timezone()}>
        <Select
          value={timezone}
          onChange={(e) => setTimezone(e.target.value)}
          className="w-full normal-case tracking-normal"
        >
          {ZONES.map((z) => (
            <option key={z} value={z}>
              {z}
            </option>
          ))}
        </Select>
      </Field>
    </Modal>
  )
}
