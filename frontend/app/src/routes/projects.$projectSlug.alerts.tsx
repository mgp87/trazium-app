import { createFileRoute } from '@tanstack/react-router'
import { AlertsScreen, loadAlerts } from '#/screens/alerts'

export const Route = createFileRoute('/projects/$projectSlug/alerts')({
  loader: ({ context }) => loadAlerts(context.project),
  component: () => <AlertsScreen {...Route.useLoaderData()} />,
})
