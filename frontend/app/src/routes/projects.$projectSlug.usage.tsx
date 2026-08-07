import { createFileRoute } from '@tanstack/react-router'
import { loadUsage, UsageScreen, validateUsageSearch } from '#/screens/usage'

export const Route = createFileRoute('/projects/$projectSlug/usage')({
  validateSearch: validateUsageSearch,
  loaderDeps: ({ search }) => ({ range: search.range }),
  loader: ({ context, deps }) => loadUsage(context.project, deps),
  component: () => <UsageScreen report={Route.useLoaderData()} range={Route.useSearch().range} />,
})
