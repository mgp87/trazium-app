import { TanStackDevtools } from '@tanstack/react-devtools'
import type { QueryClient } from '@tanstack/react-query'
import {
  createRootRouteWithContext,
  HeadContent,
  Link,
  Outlet,
  redirect,
  Scripts,
} from '@tanstack/react-router'
import { TanStackRouterDevtoolsPanel } from '@tanstack/react-router-devtools'
import { AppShell } from '#/components/app-shell'
import { Empty } from '#/components/ui'
import { getMe, listAlertEvents, listApprovals, listProjects } from '#/lib/api/client'
import { getProfile } from '#/lib/api/session'
import { isPublic } from '#/lib/guard'
import { m } from '#/paraglide/messages'
import { getLocale } from '#/paraglide/runtime'
import TanStackQueryDevtools from '../integrations/tanstack-query/devtools'
import WorkOSProvider from '../integrations/workos/provider'
import appCss from '../styles.css?url'

interface MyRouterContext {
  queryClient: QueryClient
}

export const Route = createRootRouteWithContext<MyRouterContext>()({
  /* The guard, in one place. The API authorises every request for itself, so
     this adds no authority — it decides what a browser is shown, and sends
     somebody who is not signed in to sign in rather than to a screen that
     would fail one request at a time.

     `beforeLoad` rather than the loader: a redirect thrown here happens before
     any of the shell's data is fetched, so a signed-out visitor never triggers
     a request that was always going to be refused. */
  beforeLoad: async ({ location }) => {
    if (typeof document !== 'undefined') {
      document.documentElement.setAttribute('lang', getLocale())
    }
    if (isPublic(location.pathname)) return

    const profile = await getProfile()
    if (!profile) {
      /* Where they were going, so signing in lands there rather than on the
         overview — a link somebody was sent is usually the reason they are
         signing in at all. */
      throw redirect({
        href: `/api/auth/sign-in?returnPathname=${encodeURIComponent(location.pathname)}`,
      })
    }

    /* Signed in, and belonging to nothing. Every table is behind a tenant, so
       there is nothing to show until an organisation exists. */
    if (!profile.organizationId) throw redirect({ to: '/welcome' })

    return { profile }
  },

  /* The shell's own data comes through the seam like everything else, so no
     component below it reaches for a fixture. A public page has no session and
     therefore no shell — asking for either would fail the request the guard
     just decided not to make. */
  loader: async ({ location, context }) => {
    if (isPublic(location.pathname)) return null
    const { org, viewer } = await getMe()
    return {
      /* The WorkOS organisation this session holds, which is what the switcher
         compares against — our own row for the same tenant is a different id
         seen from the other side. */
      sessionOrgId: 'profile' in context ? context.profile.organizationId : null,
      org,
      viewer,
      /* The bell shows the firings themselves, not just a count: the whole
         point of a notification list is deciding whether to stop what you are
         doing. */
      alerts: await listAlertEvents(),
      /* A decision somebody owes is the one thing in this product that waits
         on a person — so the sidebar says how many, rather than making them
         open the page to find out there are none. */
      approvals: (await listApprovals()).length,
      projects: await listProjects(),
    }
  },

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
  const data = Route.useLoaderData()
  /* Signing in, signing up, or naming a first organisation: pages that belong
     to somebody who has no organisation to be shown a shell for. */
  if (!data) return <Outlet />

  return (
    <AppShell
      org={data.org}
      sessionOrgId={data.sessionOrgId}
      alerts={data.alerts}
      approvals={data.approvals}
      viewer={data.viewer}
      projects={data.projects}
    >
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
