import { Link, useRouter } from '@tanstack/react-router'
import { Btn, Empty, PageHeader, Stamp, Table, Td, Th } from '#/components/ui'
import { listSchedules, type Scope, setScheduleEnabled } from '#/lib/api/client'
import { relative } from '#/lib/format'
import { useSpace } from '#/lib/space'
import { cn } from '#/lib/utils'
import { m } from '#/paraglide/messages'
import { getLocale } from '#/paraglide/runtime'

/* There is no "new schedule" button, and that is the design rather than a gap.
   A schedule is reconciled from what an environment points at: a promoted
   definition with a `trigger.cron` node has one, and a definition that loses
   the node stops having one within the minute. A button here would create a
   row the reconciler deletes on its next pass — a control that undoes itself
   is worse than no control. Pausing is the exception, because it is the one
   thing about a schedule that is operational rather than versioned. */

export async function loadSchedules(scope: Scope) {
  return { schedules: await listSchedules(scope) }
}

export function SchedulesScreen({ schedules }: Awaited<ReturnType<typeof loadSchedules>>) {
  const space = useSpace()
  const router = useRouter()
  const locale = getLocale()

  return (
    <>
      <PageHeader title={m.sched_title()} subtitle={m.sched_subtitle()} />

      {schedules.length === 0 ? (
        <Empty title={m.sched_empty()} hint={m.sched_empty_hint()} />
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
    </>
  )
}
