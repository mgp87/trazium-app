import { createFileRoute } from '@tanstack/react-router'
import { LogsScreen, loadLogs } from '#/screens/logs'

export const Route = createFileRoute('/projects/$projectSlug/logs')({
  loader: ({ context }) => loadLogs(context.project),
  component: () => <LogsScreen {...Route.useLoaderData()} />,
})
