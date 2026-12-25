import { createApp } from 'vue'
import App from './App.vue'
import { router } from './router'
import { loadMe, session } from './session'
import { setUnauthorizedHandler, setToken } from './api'
import { resetStore } from './store'
import './styles.css'
import { loadLang, tr } from './i18n'
import { disablePush, registerWorker } from './push'

setUnauthorizedHandler(() => {
  // 登录失效：浏览器这边的推送订阅也撤掉（服务器那边下次投递失败时会自己清理）。
  setToken(null)
  void disablePush(true)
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
