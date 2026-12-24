import { tr } from './i18n'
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
    throw new HttpError(0, { code: 'network', message: tr('连不上服务器，请检查网络后重试') })
  }
  if (res.status === 204) return undefined as T
  const text = await res.text()
  let data: any
  try {
    data = text ? JSON.parse(text) : undefined
  } catch {
    // 反向代理的错误页等非 JSON 内容。
    throw new HttpError(res.status, { code: 'http', message: tr('请求失败（{0}）', res.status) })
  }
  if (!res.ok) {
    // 只处理当前令牌失效；换账号后才返回的旧请求不影响新登录。
    if (res.status === 401 && path !== '/auth/login' && token === getToken()) onUnauthorized()
    throw new HttpError(res.status, data ?? { code: 'http', message: tr('请求失败（{0}）', res.status) })
  }
  return data as T
}

export const get = <T>(p: string) => api<T>('GET', p)
export const post = <T>(p: string, b?: unknown) => api<T>('POST', p, b ?? {})
export const put = <T>(p: string, b: unknown) => api<T>('PUT', p, b)
export const patch = <T>(p: string, b: unknown) => api<T>('PATCH', p, b)
export const del = <T>(p: string) => api<T>('DELETE', p)

/** POST 并按 SSE 读取事件；每个事件回调 (事件名, 数据)。非 2xx 抛 HttpError。 */
export async function streamPost(path: string, body: unknown, onEvent: (name: string, data: any) => void, signal?: AbortSignal): Promise<void> {
  const headers: Record<string, string> = { 'Content-Type': 'application/json', Accept: 'text/event-stream' }
  const token = getToken()
  if (token) headers.Authorization = `Bearer ${token}`
  let res: Response
  try {
    res = await fetch(`/api${path}`, { method: 'POST', headers, body: JSON.stringify(body), signal })
  } catch {
    throw new HttpError(0, { code: 'network', message: tr('连不上服务器，请检查网络后重试') })
  }
  if (!res.ok || !res.body) {
    const text = await res.text()
    let data: ApiError
    try {
      data = JSON.parse(text)
    } catch {
      data = { code: 'http', message: tr('请求失败（{0}）', res.status) }
    }
    if (res.status === 401 && token === getToken()) onUnauthorized()
    throw new HttpError(res.status, data)
  }
  const reader = res.body.getReader()
  const dec = new TextDecoder()
  let buf = ''
  for (;;) {
    const { value, done } = await reader.read()
    if (done) break
    buf += dec.decode(value, { stream: true }).replace(/\r\n/g, '\n')
    let i: number
    while ((i = buf.indexOf('\n\n')) >= 0) {
      const block = buf.slice(0, i)
      buf = buf.slice(i + 2)
      let name = 'message'
      const data: string[] = []
      for (const line of block.split('\n')) {
        if (line.startsWith('event:')) name = line.slice(6).trim()
        else if (line.startsWith('data:')) data.push(line.slice(5).replace(/^ /, ''))
      }
      if (data.length) {
        try {
          onEvent(name, JSON.parse(data.join('\n')))
        } catch {
          /* 心跳等非 JSON 数据忽略 */
        }
      }
    }
  }
}
