import { createFileRoute } from '@tanstack/react-router'
import { AlertsScreen, loadAlerts } from '#/screens/alerts'

export const Route = createFileRoute('/alerts')({
  loader: () => loadAlerts(undefined),
  component: () => <AlertsScreen {...Route.useLoaderData()} />,
})
