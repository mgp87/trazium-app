import { createFileRoute } from '@tanstack/react-router'
import { loadSchedules, SchedulesScreen } from '#/screens/schedules'

export const Route = createFileRoute('/projects/$projectSlug/schedules')({
  loader: ({ context }) => loadSchedules(context.project),
  component: () => <SchedulesScreen {...Route.useLoaderData()} />,
})
