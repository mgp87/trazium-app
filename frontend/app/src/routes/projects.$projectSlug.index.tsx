import { createFileRoute } from '@tanstack/react-router'
import { loadOverview, OverviewScreen } from '#/screens/overview'

export const Route = createFileRoute('/projects/$projectSlug/')({
  loader: ({ context }) => loadOverview(context.project),
  component: () => (
    <OverviewScreen {...Route.useLoaderData()} project={Route.useRouteContext().project} />
  ),
})
