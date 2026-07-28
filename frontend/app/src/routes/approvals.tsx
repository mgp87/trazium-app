import { useState } from 'react'
import { Link, createFileRoute } from '@tanstack/react-router'
import { listApprovals } from '#/lib/api/client'
import { Btn, Empty, PageHeader, Panel, Stamp } from '#/components/ui'
import { absolute, waiting } from '#/lib/format'
import { m } from '#/paraglide/messages'
import { getLocale } from '#/paraglide/runtime'
import type { Approval } from '#/lib/api/types'

export const Route = createFileRoute('/approvals')({
  loader: async () => ({ approvals: await listApprovals() }),
  component: Approvals,
})

function Approvals() {
  const { approvals } = Route.useLoaderData()

  return (
    <>
      <PageHeader title={m.approvals_title()} subtitle={m.approvals_subtitle()} />
      {approvals.length === 0 ? (
        <Empty title={m.approvals_empty()} hint={m.approvals_empty_hint()} />
      ) : (
        <div className="grid gap-5">
          {approvals.map((a) => (
            <ApprovalCard key={a.runId} approval={a} />
          ))}
        </div>
      )}
    </>
  )
}

function ApprovalCard({ approval }: { approval: Approval }) {
  const locale = getLocale()
  const [reason, setReason] = useState('')
  const [touched, setTouched] = useState(false)
  const missing = touched && reason.trim().length === 0

  return (
    <Panel
      label={approval.workflowName}
      meta={`${approval.env} · ${approval.node}`}
      actions={
        <Stamp tone="wait">
          {m.approvals_waiting()} {waiting(approval.waitingMs, locale)}
        </Stamp>
      }
      bodyClassName="p-0"
    >
      <div className="px-4 py-5 border-b border-rule">
        <p className="text-bone text-[1.0625rem] font-semibold leading-snug max-w-[62ch]">
          {approval.question}
        </p>
        <p className="text-bone-dim mt-3 max-w-[68ch]">{approval.summary}</p>
        <p className="app-micro text-bone-faint mt-3">
          seq {approval.seq} · {absolute(approval.requestedAt, locale)}
        </p>
      </div>

      <div className="px-4 py-4">
        <label className="block">
          <span className="app-label text-bone-faint">{m.approvals_reason()}</span>
          <textarea
            value={reason}
            onChange={(e) => setReason(e.target.value)}
            onBlur={() => setTouched(true)}
            rows={2}
            placeholder={m.approvals_reason_ph()}
            aria-invalid={missing}
            className="mt-2 w-full bg-transparent text-bone border-0 border-b border-rule py-2 placeholder:text-bone-faint focus:outline-none focus:border-copper transition-colors resize-y"
          />
        </label>
        {missing && (
          <p className="app-micro text-vermillion mt-2">{m.approvals_reason_required()}</p>
        )}

        <div className="flex flex-wrap items-center gap-2 mt-4">
          <Btn
            variant="primary"
            size="sm"
            disabled={reason.trim().length === 0}
            onClick={() => setTouched(true)}
          >
            {m.approvals_grant()}
          </Btn>
          <Btn
            variant="danger"
            size="sm"
            disabled={reason.trim().length === 0}
            onClick={() => setTouched(true)}
          >
            {m.approvals_deny()}
          </Btn>
          <Link
            to="/runs/$runId"
            params={{ runId: approval.runId }}
            className="app-label text-bone-dim hover:text-copper transition-colors ml-auto"
          >
            {m.approvals_open()} →
          </Link>
        </div>
      </div>
    </Panel>
  )
}
