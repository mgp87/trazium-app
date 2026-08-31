/* The wire.

   Requests to `/v1` are made on the server, with the signed-in person's WorkOS
   access token, and never from the browser. Two reasons, and both matter:

     - the access token stays out of the browser entirely. It is a bearer
       credential for the whole API, and a bearer credential in a tab is one
       XSS away from being someone else's;
     - the API is reached over the private network in production, so the
       browser never needs to know where it lives.

   The API authorises every request for itself — tenant by RLS, permission by
   role or scope — so this proxy adds no authority. It only carries who the
   caller already is, which is why it can be one function rather than one
   server function per endpoint. */

import { createServerFn } from '@tanstack/react-start'
import { getAuth } from '@workos/authkit-tanstack-react-start'
import { z } from 'zod'

const requestSchema = z.object({
  method: z.enum(['GET', 'POST', 'PUT', 'PATCH', 'DELETE']),
  /* Only `/v1`. The API would refuse anything else anyway, but a proxy that
     forwards arbitrary paths is a proxy someone will eventually point at the
     metadata service of whatever cloud this runs in. */
  path: z.string().startsWith('/v1/'),
  body: z.string().optional(),
  contentType: z.string().optional(),
})

/* What can cross a server-function boundary. The API only ever answers JSON,
   so saying so is both true and enough for the framework's serialiser. */
type Json = string | number | boolean | null | Json[] | { [key: string]: Json }

export class ApiError extends Error {
  constructor(
    readonly status: number,
    readonly code: string,
    message: string,
  ) {
    super(message)
    this.name = 'ApiError'
  }

  /** The caller is signed out, or their session expired mid-visit. */
  get unauthenticated() {
    return this.status === 401
  }

  /** Signed in, but this person's role does not allow it. */
  get forbidden() {
    return this.status === 403
  }
}

const call = createServerFn({ method: 'POST' })
  .inputValidator(requestSchema)
  .handler(async ({ data }) => {
    const { accessToken } = (await getAuth()) as { accessToken?: string }
    if (!accessToken) {
      throw new ApiError(401, 'unauthenticated', 'not signed in')
    }

    const base = process.env.TRAZIUM_API ?? 'http://localhost:8080'
    const res = await fetch(`${base}${data.path}`, {
      method: data.method,
      headers: {
        authorization: `Bearer ${accessToken}`,
        ...(data.body ? { 'content-type': data.contentType ?? 'application/json' } : {}),
      },
      body: data.body,
    })

    const text = await res.text()
    const parsed: Json = text ? (JSON.parse(text) as Json) : null

    if (!res.ok) {
      /* The API's error body is `{code, message}`. The code is the stable part
         and the message is written for a person — show that, rather than
         inventing our own sentence for a failure the API already described. */
      const shape = parsed as { code?: string; message?: string } | null
      throw new ApiError(res.status, shape?.code ?? 'error', shape?.message ?? `${res.status}`)
    }
    return parsed
  })

/* A response that is not JSON.

   The export answers a file — lines for a pipeline, or a tar for an auditor —
   and the proxy above parses everything as JSON, which for a tar means
   throwing. This is the same request with the same token and the same path
   check; only the reading differs.

   Base64 because a server function's result is serialised, and bytes are not.
   It costs a third in size on a download somebody asked for, which is cheaper
   than exposing the access token to the browser to avoid it. */
const fetchFile = createServerFn({ method: 'POST' })
  .inputValidator(z.object({ path: z.string().startsWith('/v1/') }))
  .handler(async ({ data }) => {
    const { accessToken } = (await getAuth()) as { accessToken?: string }
    if (!accessToken) {
      throw new ApiError(401, 'unauthenticated', 'not signed in')
    }

    const base = process.env.TRAZIUM_API ?? 'http://localhost:8080'
    const res = await fetch(`${base}${data.path}`, {
      headers: { authorization: `Bearer ${accessToken}` },
    })
    if (!res.ok) {
      const text = await res.text()
      throw new ApiError(res.status, 'error', text.slice(0, 200) || `${res.status}`)
    }

    const bytes = Buffer.from(await res.arrayBuffer())
    return {
      contentType: res.headers.get('content-type') ?? 'application/octet-stream',
      base64: bytes.toString('base64'),
    }
  })

export const api = {
  file: (path: string) => fetchFile({ data: { path } }),
  get: (path: string) => call({ data: { method: 'GET', path } }),
  post: (path: string, body?: unknown, contentType?: string) =>
    call({
      data: {
        method: 'POST',
        path,
        body: typeof body === 'string' ? body : JSON.stringify(body ?? {}),
        contentType,
      },
    }),
  put: (path: string, body?: unknown) =>
    call({ data: { method: 'PUT', path, body: JSON.stringify(body ?? {}) } }),
  patch: (path: string, body?: unknown) =>
    call({ data: { method: 'PATCH', path, body: JSON.stringify(body ?? {}) } }),
  del: (path: string) => call({ data: { method: 'DELETE', path } }),
}
