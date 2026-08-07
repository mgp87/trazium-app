import { createFileRoute, notFound, Outlet } from '@tanstack/react-router'
import { listProjects } from '#/lib/api/client'

/* The project space. Everything under /projects/$projectSlug is one project's
   record — the URL is the scope, which is what makes a scoped link mean the
   same thing to whoever opens it. The slug resolves here, once; children read
   the project from context and never look it up again. An unknown slug is a
   pasted link to something that does not exist, and renders the same
   not-found page a bad run id does. */
export const Route = createFileRoute('/projects/$projectSlug')({
  beforeLoad: async ({ params }) => {
    const project = (await listProjects()).find((p) => p.slug === params.projectSlug)
    if (!project) throw notFound()
    return { project }
  },
  component: Outlet,
})
