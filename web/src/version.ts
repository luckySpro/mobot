import { reactive } from 'vue'
import type { VersionInfo } from './api/types/VersionInfo'

/** 页面版本检查（D12）：低于最低版本必须刷新；服务端更新了则提示刷新。 */
export const version = reactive({ current: __APP_VERSION__, server: '', required: false, available: false })

export function cmp(a: string, b: string): number {
  const pa = a.split(/[.+-]/).map((x) => parseInt(x, 10) || 0)
  const pb = b.split(/[.+-]/).map((x) => parseInt(x, 10) || 0)
  for (let i = 0; i < 3; i++) if ((pa[i] ?? 0) !== (pb[i] ?? 0)) return (pa[i] ?? 0) - (pb[i] ?? 0)
  return 0
}

async function check() {
  try {
    const res = await fetch('/api/version', { cache: 'no-store' })
    if (!res.ok) return
    const v = (await res.json()) as VersionInfo
    version.server = v.server_version
    // 只认可信的成功响应；网络失败不触发强制刷新。
    version.required = cmp(version.current, v.min_client_version) < 0
    version.available = cmp(version.current, v.server_version) < 0
  } catch {
    /* 离线时不打扰 */
  }
}

export function startVersionWatch() {
  check()
  setInterval(check, 10 * 60 * 1000)
  document.addEventListener('visibilitychange', () => document.visibilityState === 'visible' && check())
}

export function reload() {
  location.reload()
}
