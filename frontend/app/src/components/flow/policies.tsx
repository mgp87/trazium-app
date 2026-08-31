import { AlertTriangle, ShieldCheck } from 'lucide-react'
import { useEffect, useState } from 'react'
import { Hash } from '#/components/ui'
import { listPolicies, listPolicyViolations } from '#/lib/api/client'
import type { PolicyRef, PolicyViolation } from '#/lib/api/types'
import { relative } from '#/lib/format'
import { m } from '#/paraglide/messages'
import { getLocale } from '#/paraglide/runtime'

/* Which policy governs this workflow, and what it has been catching.

   A policy is bound to a workflow by its own ref, so the version active in each
   environment is a fact separate from the workflow's own version — and worth
   showing here rather than making somebody read it out of a run. The recent
   violations are the other half: a budget that cut a runaway agent or a deny
   pattern that fired is the policy doing its job, and a tab that only showed
   the binding would hide the thing the binding is for. */
export function PoliciesPane({ slug }: { slug: string }) {
  const locale = getLocale()
  const [refs, setRefs] = useState<PolicyRef[]>([])
  const [violations, setViolations] = useState<PolicyViolation[]>([])

  useEffect(() => {
    let live = true
    listPolicies(slug)
      .then((r) => live && setRefs(r))
      .catch(() => {})
    listPolicyViolations(slug)
      .then((v) => live && setViolations(v))
      .catch(() => {})
    return () => {
      live = false
    }
  }, [slug])

  return (
    <div className="p-4 space-y-6">
      <section>
        <h3 className="app-label text-bone-faint mb-2">{m.policies_active()}</h3>
        {refs.length === 0 ? (
          <p className="app-micro text-bone-faint max-w-[60ch]">{m.policies_none()}</p>
        ) : (
          <ul className="space-y-2">
            {refs.map((ref) => (
              <li key={ref.envSlug} className="flex items-baseline gap-3 flex-wrap">
                <ShieldCheck className="size-3.5 text-copper shrink-0 self-center" />
                <span className="app-label text-bone">{ref.envSlug}</span>
                <span className="text-bone-dim">{ref.name ?? m.policies_unnamed()}</span>
                <Hash value={ref.policyHash} />
                <span className="app-micro text-bone-faint ml-auto">
                  {ref.updatedBy} · {relative(ref.updatedAt, locale)}
                </span>
              </li>
            ))}
          </ul>
        )}
      </section>

      <section>
        <h3 className="app-label text-bone-faint mb-2">{m.policies_violations()}</h3>
        {violations.length === 0 ? (
          <p className="app-micro text-bone-faint">{m.policies_no_violations()}</p>
        ) : (
          <ul className="divide-y divide-rule">
            {violations.map((v) => (
              <li key={`${v.runId}-${v.at}`} className="py-2.5">
                <div className="flex items-baseline gap-2 flex-wrap">
                  <AlertTriangle className="size-3.5 text-vermillion shrink-0 self-center" />
                  <code className="app-data text-vermillion">{v.rule}</code>
                  {v.node && <code className="app-micro text-bone-faint">{v.node}</code>}
                  <span className="app-micro text-bone-faint ml-auto">
                    {relative(v.at, locale)}
                  </span>
                </div>
                <p className="text-bone-dim mt-1 pl-5">{v.detail}</p>
              </li>
            ))}
          </ul>
        )}
      </section>
    </div>
  )
}
