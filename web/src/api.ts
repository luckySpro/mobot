import type { ApiError } from './api/types/ApiError'

const TOKEN_KEY = 'mobot.token'

export class HttpError extends Error {
  constructor(public status: number, public body: ApiError) {
    super(body.message)
  }
}

export function getToken(): string | null {
  return localStorage.getItem(TOKEN_KEY)
}
export function setToken(t: string | null) {
  if (t) localStorage.setItem(TOKEN_KEY, t)
  else localStorage.removeItem(TOKEN_KEY)
}

let onUnauthorized: () => void = () => {}
export function setUnauthorizedHandler(f: () => void) {
  onUnauthorized = f
}

export async function api<T>(method: string, path: string, body?: unknown): Promise<T> {
  const headers: Record<string, string> = {}
  const token = getToken()
  if (token) headers.Authorization = `Bearer ${token}`
  if (body !== undefined) headers['Content-Type'] = 'application/json'
  let res: Response
  try {
    res = await fetch(`/api${path}`, { method, headers, body: body === undefined ? undefined : JSON.stringify(body) })
  } catch {
    throw new HttpError(0, { code: 'network', message: '连不上服务器，请检查网络后重试' })
  }
  if (res.status === 204) return undefined as T
  const text = await res.text()
  const data = text ? JSON.parse(text) : undefined
  if (!res.ok) {
    if (res.status === 401 && path !== '/auth/login') onUnauthorized()
    throw new HttpError(res.status, data ?? { code: 'http', message: `请求失败（${res.status}）` })
  }
  return data as T
}

export const get = <T>(p: string) => api<T>('GET', p)
export const post = <T>(p: string, b?: unknown) => api<T>('POST', p, b ?? {})
export const put = <T>(p: string, b: unknown) => api<T>('PUT', p, b)
export const patch = <T>(p: string, b: unknown) => api<T>('PATCH', p, b)
export const del = <T>(p: string) => api<T>('DELETE', p)
