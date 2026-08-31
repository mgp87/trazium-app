import { createFileRoute } from '@tanstack/react-router'
import { listCassettes } from '#/lib/api/client'
import { Cassettes } from '#/screens/cassettes'

export const Route = createFileRoute('/cassettes')({
  loader: async () => ({ cassettes: await listCassettes() }),
  component: () => <Cassettes {...Route.useLoaderData()} />,
})
