import { createFileRoute } from '@tanstack/react-router'
import { loadRunDetail, RunDetailScreen } from '#/screens/run-detail'

export const Route = createFileRoute('/projects/$projectSlug/runs/$runId')({
  loader: ({ params }) => loadRunDetail(params.runId),
  component: () => <RunDetailScreen {...Route.useLoaderData()} />,
})
