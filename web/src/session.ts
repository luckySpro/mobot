import { locale, tr } from './i18n'
import { reactive } from 'vue'
import type { User } from './api/types/User'
import { get, getToken, HttpError, post, setToken } from './api'
import { resetStore } from './store'
import { disablePush } from './push'

export const session = reactive({
  user: null as User | null,
  ready: false,
  offline: false,
  toast: '' as string,
  theme: (document.documentElement.dataset.theme || 'dark') as 'dark' | 'light',
})

export async function loadMe() {
  if (!getToken()) {
    session.ready = true
    return
  }
  try {
    session.user = await get<User>('/me')
  } catch (e) {
    session.user = null
    // 连不上服务器或服务端出错时令牌仍有效，提示重试而不是让人重新登录。
    session.offline = !(e instanceof HttpError && (e.status === 401 || e.status === 403))
  } finally {
    session.ready = true
  }
}

export async function logout() {
  await disablePush()
  try {
    await post('/auth/logout')
  } catch {
    /* 令牌可能已失效，忽略 */
  }
  setToken(null)
  session.user = null
  resetStore()
}

let toastTimer: number | undefined
export function toast(msg: string) {
  session.toast = msg
  clearTimeout(toastTimer)
  toastTimer = window.setTimeout(() => (session.toast = ''), 2600)
}

export function setTheme(t: 'dark' | 'light') {
  session.theme = t
  document.documentElement.dataset.theme = t
  localStorage.setItem('mobot.theme', t)
  document.querySelector('meta[name=theme-color]')?.setAttribute('content', t === 'dark' ? '#141414' : '#F8F4ED')
}

export function fmtTime(iso: string | null | undefined): string {
  if (!iso) return ''
  const d = new Date(iso)
  const now = new Date()
  const hm = d.toLocaleTimeString(locale(), { hour: '2-digit', minute: '2-digit', hourCycle: 'h23' })
  if (d.toDateString() === now.toDateString()) return tr('今天 {0}', hm)
  return `${d.toLocaleDateString(locale(), { month: 'short', day: 'numeric' })} ${hm}`
}
