import { createFileRoute } from '@tanstack/react-router'
import { loadWorkflows, WorkflowsScreen } from '#/screens/workflows'

export const Route = createFileRoute('/projects/$projectSlug/workflows/')({
  loader: ({ context }) => loadWorkflows(context.project),
  component: () => (
    <WorkflowsScreen {...Route.useLoaderData()} scopedProject={Route.useRouteContext().project} />
  ),
})
