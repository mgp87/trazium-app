import { createFileRoute } from '@tanstack/react-router'
import { loadSchedules, SchedulesScreen } from '#/screens/schedules'

export const Route = createFileRoute('/schedules')({
  loader: () => loadSchedules(undefined),
  component: () => <SchedulesScreen {...Route.useLoaderData()} />,
})
