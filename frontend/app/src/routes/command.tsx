import { createFileRoute } from '@tanstack/react-router'
import { listBoundaries, listSwitches } from '#/lib/api/client'
import { Command } from '#/screens/command'

export const Route = createFileRoute('/command')({
  loader: async () => ({
    switches: await listSwitches(),
    boundaries: await listBoundaries(),
  }),
  component: () => <Command {...Route.useLoaderData()} />,
})
