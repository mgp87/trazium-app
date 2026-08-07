import { createFileRoute } from '@tanstack/react-router'
import { LogDetailScreen, loadLogDetail } from '#/screens/log-detail'

export const Route = createFileRoute('/projects/$projectSlug/logs_/$runId/$seq')({
  loader: ({ params }) => loadLogDetail(params.runId, params.seq),
  component: () => <LogDetailScreen {...Route.useLoaderData()} />,
})
