import { createApp } from 'vue'
import App from './App.vue'
import { router } from './router'
import { loadMe, session } from './session'
import { setUnauthorizedHandler, setToken } from './api'
import './styles.css'

setUnauthorizedHandler(() => {
  setToken(null)
  session.user = null
  router.replace({ name: 'login', query: { next: router.currentRoute.value.fullPath } })
})

loadMe().then(() => createApp(App).use(router).mount('#app'))
