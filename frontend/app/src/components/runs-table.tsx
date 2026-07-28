import { Link } from '@tanstack/react-router'
import { AlertTriangle } from 'lucide-react'
import type { Run } from '#/lib/api/types'
import { StateStamp, Table, Td, Th } from './ui'
import { duration, money, relative } from '#/lib/format'
import { getLocale } from '#/paraglide/runtime'
import { m } from '#/paraglide/messages'

export function RunsTable({ runs, compact = false }: { runs: Run[]; compact?: boolean }) {
  const locale = getLocale()

  return (
    <Table>
      <thead>
        <tr>
          <Th className="w-px">{m.common_run()}</Th>
          <Th>{m.common_workflow()}</Th>
          {!compact && <Th>{m.common_environment()}</Th>}
          <Th>{m.common_state()}</Th>
          {!compact && <Th className="text-right">{m.common_steps()}</Th>}
          <Th className="text-right">{m.common_duration()}</Th>
          {!compact && <Th className="text-right">{m.common_cost()}</Th>}
          <Th className="text-right">{m.common_started()}</Th>
          <Th className="text-right">{m.common_verify()}</Th>
        </tr>
      </thead>
      <tbody>
        {runs.map((run) => (
          <tr
            key={run.id}
            data-diverged={run.chainOk === false ? '' : undefined}
            className="group transition-colors hover:bg-copper/5 data-diverged:bg-vermillion/6"
          >
            <Td className="p-0">
              <Link
                to="/runs/$runId"
                params={{ runId: run.id }}
                className="block px-4 py-3 text-copper hover:text-copper-bright transition-colors"
              >
                {run.id.slice(0, 8)}
              </Link>
            </Td>
            <Td className="text-bone">{run.workflowName}</Td>
            {!compact && <Td className="text-bone-faint">{run.env}</Td>}
            <Td>
              <StateStamp state={run.state} />
            </Td>
            {!compact && <Td className="text-right text-bone-dim">{run.steps}</Td>}
            <Td className="text-right text-bone-dim">{duration(run.durationMs, locale)}</Td>
            {!compact && (
              <Td className="text-right text-bone-dim">{money(run.costUsd, locale)}</Td>
            )}
            <Td className="text-right text-bone-faint">{relative(run.startedAt, locale)}</Td>
            <Td className="text-right">
              {run.chainOk === false ? (
                <span className="inline-flex items-center gap-1.5 text-vermillion font-semibold">
                  <AlertTriangle className="size-3.5" />
                  {m.run_seq({ seq: String(run.divergesAt) })}
                </span>
              ) : run.chainOk === true ? (
                <span className="text-verdigris">✓ {m.ledger_ok()}</span>
              ) : (
                <span className="text-bone-faint">—</span>
              )}
            </Td>
          </tr>
        ))}
      </tbody>
    </Table>
  )
}
