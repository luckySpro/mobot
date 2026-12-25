// mobot 的 Service Worker：只处理网页推送，不缓存页面（页面版本由服务端控制）。
self.addEventListener('install', () => self.skipWaiting())
self.addEventListener('activate', (e) => e.waitUntil(self.clients.claim()))

self.addEventListener('push', (e) => {
  let d = {}
  try {
    d = e.data ? e.data.json() : {}
  } catch {
    d = { title: 'mobot', body: e.data ? e.data.text() : '' }
  }
  const url = typeof d.url === 'string' && d.url.startsWith('/') ? d.url : '/'
  e.waitUntil(
    self.registration.showNotification(d.title || 'mobot', {
      body: d.body || '',
      icon: '/favicon.svg',
      badge: '/favicon.svg',
      tag: url,
      data: { url },
    }),
  )
})

self.addEventListener('notificationclick', (e) => {
  e.notification.close()
  const url = (e.notification.data && e.notification.data.url) || '/'
  e.waitUntil(
    (async () => {
      const list = await self.clients.matchAll({ type: 'window', includeUncontrolled: true })
      for (const c of list) {
        if (new URL(c.url).origin !== self.location.origin || !('focus' in c)) continue
        try {
          // 不受这个 worker 控制的窗口不能 navigate，会失败：那就新开一个。
          const w = 'navigate' in c ? await c.navigate(url) : null
          if (w) return w.focus()
        } catch {
          /* 换新窗口打开 */
        }
        break
      }
      return self.clients.openWindow(url)
    })(),
  )
})
