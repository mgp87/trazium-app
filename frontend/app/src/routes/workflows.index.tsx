import { createFileRoute } from '@tanstack/react-router'
import { loadWorkflows, WorkflowsScreen } from '#/screens/workflows'

export const Route = createFileRoute('/workflows/')({
  loader: () => loadWorkflows(undefined),
  component: () => <WorkflowsScreen {...Route.useLoaderData()} scopedProject={null} />,
})
