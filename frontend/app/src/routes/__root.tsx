import { TanStackDevtools } from '@tanstack/react-devtools'
import type { QueryClient } from '@tanstack/react-query'
import {
  createRootRouteWithContext,
  HeadContent,
  Link,
  Outlet,
  Scripts,
} from '@tanstack/react-router'
import { TanStackRouterDevtoolsPanel } from '@tanstack/react-router-devtools'
import { AppShell } from '#/components/app-shell'
import { Empty } from '#/components/ui'
import { getViewer, listAlertEvents, listOrgs, listProjects } from '#/lib/api/client'
import { m } from '#/paraglide/messages'
import { getLocale } from '#/paraglide/runtime'
import TanStackQueryDevtools from '../integrations/tanstack-query/devtools'
import WorkOSProvider from '../integrations/workos/provider'
import appCss from '../styles.css?url'

interface MyRouterContext {
  queryClient: QueryClient
}

export const Route = createRootRouteWithContext<MyRouterContext>()({
  beforeLoad: async () => {
    if (typeof document !== 'undefined') {
      document.documentElement.setAttribute('lang', getLocale())
    }
  },

  /* The shell's own data comes through the seam like everything else, so no
     component below it reaches for a fixture. */
  loader: async () => ({
    org: (await listOrgs())[0],
    /* The bell shows the firings themselves, not just a count: the whole point
       of a notification list is deciding whether to stop what you are doing. */
    alerts: await listAlertEvents(),
    viewer: await getViewer(),
    projects: await listProjects(),
  }),

  head: () => ({
    meta: [
      { charSet: 'utf-8' },
      { name: 'viewport', content: 'width=device-width, initial-scale=1' },
      { name: 'theme-color', content: '#0f1729' },
      { title: 'Trazium' },
      /* The application is not a public surface: no indexing, no snippets,
         no cached copies, and deliberately no Open Graph metadata. */
      {
        name: 'robots',
        content: 'noindex, nofollow, noarchive, nosnippet, noimageindex',
      },
      { name: 'googlebot', content: 'noindex, nofollow, noarchive, nosnippet' },
      { name: 'referrer', content: 'same-origin' },
    ],
    links: [
      { rel: 'stylesheet', href: appCss },
      {
        rel: 'icon',
        href: '/favicon-96x96.png',
        type: 'image/png',
        sizes: '96x96',
      },
      { rel: 'icon', href: '/favicon.ico', sizes: 'any' },
      { rel: 'apple-touch-icon', href: '/apple-touch-icon.png' },
      { rel: 'preconnect', href: 'https://fonts.googleapis.com' },
      {
        rel: 'preconnect',
        href: 'https://fonts.gstatic.com',
        crossOrigin: 'anonymous',
      },
    ],
  }),

  shellComponent: RootDocument,
  component: RootLayout,
  /* A bad id in a pasted link used to blank the application. It now says what
     was not found and offers the way back, inside the shell. */
  errorComponent: ({ error }) => <Failure message={error.message} />,
  notFoundComponent: () => <Failure message={m.error_not_found()} />,
})

function Failure({ message }: { message: string }) {
  return (
    <div className="px-5 md:px-8 py-8">
      <Empty title={m.error_title()} hint={message} action={<BackHome />} />
    </div>
  )
}

function BackHome() {
  return (
    <Link
      to="/"
      className="app-label border border-copper text-copper px-4 py-2.5 hover:bg-copper hover:text-ink-deep transition-colors"
    >
      {m.nav_overview()}
    </Link>
  )
}

function RootLayout() {
  const { org, alerts, viewer, projects } = Route.useLoaderData()
  return (
    <AppShell org={org} alerts={alerts} viewer={viewer} projects={projects}>
      <Outlet />
    </AppShell>
  )
}

function RootDocument({ children }: { children: React.ReactNode }) {
  return (
    <html lang={getLocale()}>
      <head>
        <HeadContent />
      </head>
      <body>
        <WorkOSProvider>
          {children}
          <TanStackDevtools
            config={{ position: 'bottom-right' }}
            plugins={[
              {
                name: 'Tanstack Router',
                render: <TanStackRouterDevtoolsPanel />,
              },
              TanStackQueryDevtools,
            ]}
          />
        </WorkOSProvider>
        <Scripts />
      </body>
    </html>
  )
}
