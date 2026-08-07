import { useForm } from '@tanstack/react-form'
import { createFileRoute, Link } from '@tanstack/react-router'
import { Btn, Empty, PageHeader, Panel, Stamp } from '#/components/ui'
import { listApprovals } from '#/lib/api/client'
import type { Approval } from '#/lib/api/types'
import { absolute, waiting } from '#/lib/format'
import { approvalDecisionSchema } from '#/lib/schema'
import { m } from '#/paraglide/messages'
import { getLocale } from '#/paraglide/runtime'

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

  /* The reason is the evidence. Zod owns the rule, the form owns the timing —
     validate on blur and on change once touched, so a decision cannot be
     submitted without something a later reader could actually use. */
  const form = useForm({
    defaultValues: { reason: '' },
    validators: { onChange: approvalDecisionSchema },
    onSubmit: async ({ value }) => {
      // POST /v1/approvals/:run_id/grant — writes the actor and this reason
      // into the chain. No API yet; the shape is what matters here.
      console.log('approval decision', { runId: approval.runId, ...value })
    },
  })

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

      <form
        className="px-4 py-4"
        onSubmit={(e) => {
          e.preventDefault()
          void form.handleSubmit()
        }}
      >
        <form.Field name="reason">
          {(field) => {
            const errors = field.state.meta.errors
            const showError = field.state.meta.isTouched && errors.length > 0
            return (
              <>
                <label className="block">
                  <span className="app-label text-bone-faint">{m.approvals_reason()}</span>
                  <textarea
                    name={field.name}
                    value={field.state.value}
                    onChange={(e) => field.handleChange(e.target.value)}
                    onBlur={field.handleBlur}
                    rows={2}
                    placeholder={m.approvals_reason_ph()}
                    aria-invalid={showError}
                    aria-describedby={showError ? `${field.name}-error` : undefined}
                    className="mt-2 w-full bg-transparent text-bone border-0 border-b border-rule py-2 placeholder:text-bone-faint focus:outline-none focus:border-copper transition-colors resize-y"
                  />
                </label>
                {showError && (
                  <p
                    id={`${field.name}-error`}
                    role="alert"
                    className="app-micro text-vermillion mt-2"
                  >
                    {m.approvals_reason_required()}
                  </p>
                )}
              </>
            )
          }}
        </form.Field>

        <form.Subscribe selector={(s) => [s.canSubmit, s.isSubmitting] as const}>
          {([canSubmit, isSubmitting]) => (
            <div className="flex flex-wrap items-center gap-2 mt-4">
              <Btn type="submit" variant="primary" size="sm" disabled={!canSubmit || isSubmitting}>
                {m.approvals_grant()}
              </Btn>
              <Btn type="submit" variant="danger" size="sm" disabled={!canSubmit || isSubmitting}>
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
          )}
        </form.Subscribe>
      </form>
    </Panel>
  )
}
