/** 网页推送：浏览器订阅后，服务端用 VAPID 签名投递；不需要任何开发者账号。 */
import { get, post } from './api'
import { isDesktop } from './desktop'
import type { PushInfo } from './api/types/PushInfo'

export type PushState = 'unsupported' | 'disabled' | 'denied' | 'off' | 'on'

/** iOS 只有添加到主屏幕后才支持推送。 */
export const needsHomeScreen = () =>
  /iPhone|iPad|iPod/.test(navigator.userAgent) && !(navigator as { standalone?: boolean }).standalone

export function supported() {
  return !isDesktop() && window.isSecureContext && 'serviceWorker' in navigator && 'PushManager' in window && 'Notification' in window
}

export async function registerWorker() {
  if (!supported()) return null
  try {
    return await navigator.serviceWorker.register('/sw.js', { scope: '/' })
  } catch {
    return null
  }
}

async function current(): Promise<PushSubscription | null> {
  const reg = await navigator.serviceWorker.getRegistration('/')
  return (await reg?.pushManager.getSubscription()) ?? null
}

export async function pushState(): Promise<{ state: PushState; info: PushInfo | null }> {
  const info = await get<PushInfo>('/push').catch(() => null)
  if (!supported()) return { state: 'unsupported', info }
  if (!info?.enabled) return { state: 'disabled', info }
  if (Notification.permission === 'denied') return { state: 'denied', info }
  return { state: (await current()) ? 'on' : 'off', info }
}

function keyBytes(b64: string) {
  const s = atob(b64.replace(/-/g, '+').replace(/_/g, '/') + '='.repeat((4 - (b64.length % 4)) % 4))
  return Uint8Array.from(s, (c) => c.charCodeAt(0))
}

function label() {
  const ua = navigator.userAgent
  const os = /Android/.test(ua) ? 'Android' : /iPhone|iPad/.test(ua) ? 'iOS' : /Mac/.test(ua) ? 'macOS' : /Windows/.test(ua) ? 'Windows' : 'Linux'
  const br = /Edg\//.test(ua) ? 'Edge' : /Firefox\//.test(ua) ? 'Firefox' : /Chrome\//.test(ua) ? 'Chrome' : /Safari\//.test(ua) ? 'Safari' : ''
  return [br, os].filter(Boolean).join(' · ')
}

export async function enablePush(publicKey: string) {
  if ((await Notification.requestPermission()) !== 'granted') throw new Error('denied')
  // 注册失败时不去等 serviceWorker.ready：没有可用的 worker 时它永远不会返回。
  const reg = await registerWorker()
  if (!reg) throw new Error('worker')
  let sub = await reg.pushManager.getSubscription()
  if (!sub) sub = await reg.pushManager.subscribe({ userVisibleOnly: true, applicationServerKey: keyBytes(publicKey) })
  const j = sub.toJSON()
  try {
    await post('/push/subscribe', { endpoint: j.endpoint, keys: { p256dh: j.keys?.p256dh, auth: j.keys?.auth }, label: label() })
  } catch (e) {
    // 服务器没存下：撤掉浏览器这边的订阅，免得界面显示已开启却收不到。
    await sub.unsubscribe().catch(() => {})
    throw e
  }
}

/**
 * 关掉这台设备的通知。退出登录前也会调用：别让下一个登录的人收到上一个账号的通知。
 * `localOnly`：登录已失效时只撤浏览器这边，不再请求服务器（请求会再次 401）。
 */
export async function disablePush(localOnly = false) {
  if (!supported()) return
  const sub = await current().catch(() => null)
  if (!sub) return
  if (!localOnly) await post('/push/unsubscribe', { endpoint: sub.endpoint }).catch(() => {})
  await sub.unsubscribe().catch(() => {})
}
