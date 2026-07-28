import { createRouter as createTanStackRouter } from '@tanstack/react-router'
import { routeTree } from './routeTree.gen'

import { setupRouterSsrQueryIntegration } from '@tanstack/react-router-ssr-query'
import { deLocalizeUrl, localizeUrl } from './paraglide/runtime'
import { getContext } from './integrations/tanstack-query/root-provider'

function stripTrailingSlash(url: URL): URL {
  if (url.pathname.length > 1 && url.pathname.endsWith('/')) {
    url.pathname = url.pathname.slice(0, -1)
  }
  return url
}

export function getRouter() {
  const context = getContext()

  const router = createTanStackRouter({
    routeTree,
    context,
    scrollRestoration: true,
    defaultPreload: 'intent',
    defaultPreloadStaleTime: 0,
    /* Paraglide's URL strategy puts the locale in the path (/es/runs), but the
       route tree only knows the unprefixed paths. Strip the locale on the way
       in, put it back on every href we emit. English stays unprefixed. */
    trailingSlash: 'never',
    rewrite: {
      input: ({ url }) => deLocalizeUrl(url),
      // localizeUrl('/') yields '/es/' while '/es' has no trailing slash, and
      // that asymmetry makes the router bounce /es → /es/ → /es forever.
      output: ({ url }) => stripTrailingSlash(localizeUrl(url)),
    },
  })

  setupRouterSsrQueryIntegration({ router, queryClient: context.queryClient })

  return router
}

declare module '@tanstack/react-router' {
  interface Register {
    router: ReturnType<typeof getRouter>
  }
}
