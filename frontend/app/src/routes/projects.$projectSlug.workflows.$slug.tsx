import { createFileRoute } from '@tanstack/react-router'
import { loadWorkflowEditor, WorkflowEditorScreen } from '#/screens/workflow-editor'

export const Route = createFileRoute('/projects/$projectSlug/workflows/$slug')({
  loader: ({ params }) => loadWorkflowEditor(params.slug),
  component: () => <WorkflowEditorScreen {...Route.useLoaderData()} />,
})
