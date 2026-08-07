import { createFileRoute } from '@tanstack/react-router'
import { loadUsage, UsageScreen, validateUsageSearch } from '#/screens/usage'

export const Route = createFileRoute('/usage')({
  validateSearch: validateUsageSearch,
  loaderDeps: ({ search }) => ({ range: search.range }),
  loader: ({ deps }) => loadUsage(undefined, deps),
  component: () => <UsageScreen report={Route.useLoaderData()} range={Route.useSearch().range} />,
})
