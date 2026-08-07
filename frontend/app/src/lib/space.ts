import { useParams } from '@tanstack/react-router'
import { useMemo } from 'react'

/* Which space a component is rendering in.

   The app has two URL spaces over the same screens: the organisation at the
   root (/runs) and one project under its slug (/projects/hiring/runs). A
   shared screen or component cannot hardcode either, so it asks this hook for
   its links: the answer keeps every internal link inside the space the reader
   is already in.

   Only `projectSlug` is read — `slug` also exists in the params but names a
   workflow, and in the org space nothing is set at all. The URL is identical
   on server and client, so this is SSR-safe by construction. */

/** A link target in whichever space the caller renders in. */
export type SpaceLink = { to: string; params: Record<string, string> }

export interface Space {
  /** The project slug when inside /projects/$projectSlug, else null. */
  projectSlug: string | null
  overview: SpaceLink
  runs: SpaceLink
  runDetail: (runId: string) => SpaceLink
  logs: SpaceLink
  logDetail: (runId: string, seq: string | number) => SpaceLink
  usage: SpaceLink
  approvals: SpaceLink
  alerts: SpaceLink
  workflows: SpaceLink
  workflow: (slug: string) => SpaceLink
  schedules: SpaceLink
}

export function useSpace(): Space {
  const { projectSlug } = useParams({ strict: false }) as { projectSlug?: string }
  /* Stable per slug, so a memo or effect can depend on `space` itself without
     re-running every render. */
  return useMemo(() => buildSpace(projectSlug), [projectSlug])
}

function buildSpace(projectSlug: string | undefined): Space {
  if (projectSlug) {
    const base = { projectSlug }
    return {
      projectSlug,
      overview: { to: '/projects/$projectSlug', params: base },
      runs: { to: '/projects/$projectSlug/runs', params: base },
      runDetail: (runId) => ({
        to: '/projects/$projectSlug/runs/$runId',
        params: { ...base, runId },
      }),
      logs: { to: '/projects/$projectSlug/logs', params: base },
      logDetail: (runId, seq) => ({
        to: '/projects/$projectSlug/logs/$runId/$seq',
        params: { ...base, runId, seq: String(seq) },
      }),
      usage: { to: '/projects/$projectSlug/usage', params: base },
      approvals: { to: '/projects/$projectSlug/approvals', params: base },
      alerts: { to: '/projects/$projectSlug/alerts', params: base },
      workflows: { to: '/projects/$projectSlug/workflows', params: base },
      workflow: (slug) => ({
        to: '/projects/$projectSlug/workflows/$slug',
        params: { ...base, slug },
      }),
      schedules: { to: '/projects/$projectSlug/schedules', params: base },
    }
  }

  return {
    projectSlug: null,
    overview: { to: '/', params: {} },
    runs: { to: '/runs', params: {} },
    runDetail: (runId) => ({ to: '/runs/$runId', params: { runId } }),
    logs: { to: '/logs', params: {} },
    logDetail: (runId, seq) => ({ to: '/logs/$runId/$seq', params: { runId, seq: String(seq) } }),
    usage: { to: '/usage', params: {} },
    approvals: { to: '/approvals', params: {} },
    alerts: { to: '/alerts', params: {} },
    workflows: { to: '/workflows', params: {} },
    workflow: (slug) => ({ to: '/workflows/$slug', params: { slug } }),
    schedules: { to: '/schedules', params: {} },
  }
}
