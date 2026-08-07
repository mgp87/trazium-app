import { createFileRoute } from '@tanstack/react-router'
import { loadRuns, RunsScreen, validateRunsSearch } from '#/screens/runs'

export const Route = createFileRoute('/runs/')({
  validateSearch: validateRunsSearch,
  loaderDeps: ({ search }) => search,
  loader: ({ deps }) => loadRuns(undefined, deps),
  component: () => <RunsScreen {...Route.useLoaderData()} search={Route.useSearch()} />,
})
