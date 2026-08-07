import { createFileRoute } from '@tanstack/react-router'
import { ApprovalsScreen, loadApprovals } from '#/screens/approvals'

export const Route = createFileRoute('/approvals')({
  loader: () => loadApprovals(undefined),
  component: () => <ApprovalsScreen {...Route.useLoaderData()} />,
})
