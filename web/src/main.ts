import { createApp } from 'vue'
import App from './App.vue'
import { router } from './router'
import { loadMe, session } from './session'
import { setUnauthorizedHandler, setToken } from './api'
import { resetStore } from './store'
import './styles.css'
import { loadLang, tr } from './i18n'
import { registerWorker } from './push'

setUnauthorizedHandler(() => {
  setToken(null)
  session.user = null
  resetStore()
  router.replace({ name: 'login', query: { next: router.currentRoute.value.fullPath } })
})

Promise.all([loadLang(), loadMe()]).then(() => {
  const app = createApp(App).use(router)
  app.config.globalProperties.tr = tr
  app.mount('#app')
  // 已经开过推送的浏览器，每次打开都确认 Service Worker 在。
  registerWorker()
})
