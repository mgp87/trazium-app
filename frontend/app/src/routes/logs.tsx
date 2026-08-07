import { createFileRoute } from '@tanstack/react-router'
import { LogsScreen, loadLogs } from '#/screens/logs'

export const Route = createFileRoute('/logs')({
  loader: () => loadLogs(undefined),
  component: () => <LogsScreen {...Route.useLoaderData()} />,
})
