import { createFileRoute } from '@tanstack/react-router'
import { loadRuns, RunsScreen, validateRunsSearch } from '#/screens/runs'

export const Route = createFileRoute('/projects/$projectSlug/runs/')({
  validateSearch: validateRunsSearch,
  loaderDeps: ({ search }) => search,
  loader: ({ context, deps }) => loadRuns(context.project, deps),
  component: () => <RunsScreen {...Route.useLoaderData()} search={Route.useSearch()} />,
})
