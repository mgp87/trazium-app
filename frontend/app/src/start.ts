import { createCsrfMiddleware, createMiddleware, createStart } from '@tanstack/react-start'

import { authkitMiddleware } from '@workos/authkit-tanstack-react-start'

import { paraglideMiddleware } from './paraglide/server'

const csrfMiddleware = createCsrfMiddleware({
  filter: (context) => context.handlerType === 'serverFn',
})

/* Paraglide's URL strategy reads the locale off the request path (/es/...).
   Without this, getLocale() is always the base locale on the server, the
   router's rewrite emits unprefixed hrefs, and every /es/* URL bounces to its
   English equivalent. The router's rewrite handles the path; this supplies the
   locale that rewrite depends on. */
const localeMiddleware = createMiddleware({ type: 'request' }).server(
  ({ request, next }) => paraglideMiddleware(request, () => next()),
)

export const startInstance = createStart(() => ({
  requestMiddleware: [csrfMiddleware, localeMiddleware, authkitMiddleware()],
}))
