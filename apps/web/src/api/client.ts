// the typed api client. types come from contracts/whio-api-v1.openapi.json
// via tools/generate-web-api-contract.sh. never hand-write request types.
import createClient from 'openapi-fetch'
import type { components, paths } from './schema'

export type Schemas = components['schemas']

export const api = createClient<paths>({ baseUrl: '', credentials: 'same-origin' })

/** an error body from the api: { code, message, request_id }. */
export class ApiError extends Error {
  constructor(
    readonly status: number,
    readonly code: string,
    message: string,
    readonly requestId?: string,
  ) {
    super(message)
  }
}

interface Result<T> { data?: T; error?: unknown; response: Response }

/** unwrap an openapi-fetch result: the data, or throw an ApiError. */
export async function unwrap<T>(call: Promise<Result<T>>): Promise<T> {
  const { data, error, response } = await call
  if (response.ok) return data as T
  const body = (error ?? {}) as { code?: string; message?: string; request_id?: string }
  throw new ApiError(response.status, body.code ?? 'http_error', body.message ?? response.statusText, body.request_id)
}

export const isUnauthorized = (e: unknown) => e instanceof ApiError && e.status === 401
