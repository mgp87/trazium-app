import { createFileRoute } from '@tanstack/react-router'
import { loadOverview, OverviewScreen } from '#/screens/overview'

export const Route = createFileRoute('/')({
  loader: () => loadOverview(undefined),
  component: () => <OverviewScreen {...Route.useLoaderData()} project={null} />,
})
