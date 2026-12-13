import { locale, tr } from './i18n'
import { reactive } from 'vue'
import type { User } from './api/types/User'
import { get, getToken, post, setToken } from './api'

export const session = reactive({
  user: null as User | null,
  ready: false,
  drawer: false,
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
  } catch {
    session.user = null
  } finally {
    session.ready = true
  }
}

export async function logout() {
  try {
    await post('/auth/logout')
  } catch {
    /* 令牌可能已失效，忽略 */
  }
  setToken(null)
  session.user = null
  session.drawer = false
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
}

export function fmtTime(iso: string | null | undefined): string {
  if (!iso) return ''
  const d = new Date(iso)
  const now = new Date()
  const hm = d.toLocaleTimeString(locale(), { hour: '2-digit', minute: '2-digit', hour12: false })
  if (d.toDateString() === now.toDateString()) return tr('今天 {0}', hm)
  return `${d.toLocaleDateString(locale(), { month: 'short', day: 'numeric' })} ${hm}`
}
