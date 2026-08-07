import { createFileRoute } from '@tanstack/react-router'
import { ApprovalsScreen, loadApprovals } from '#/screens/approvals'

export const Route = createFileRoute('/projects/$projectSlug/approvals')({
  loader: ({ context }) => loadApprovals(context.project),
  component: () => <ApprovalsScreen {...Route.useLoaderData()} />,
})
