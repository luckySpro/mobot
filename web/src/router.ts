import { createRouter, createWebHistory } from 'vue-router'
import { session } from './session'

export const router = createRouter({
  history: createWebHistory(),
  routes: [
    { path: '/login', name: 'login', component: () => import('./views/Login.vue'), meta: { public: true } },
    {
      path: '/',
      component: () => import('./views/Shell.vue'),
      children: [
        { path: '', name: 'home', component: () => import('./views/Welcome.vue') },
        { path: 'a/:id', name: 'assistant', component: () => import('./views/AssistantPage.vue') },
        { path: 'a/:id/info', name: 'assistant-info', component: () => import('./views/AssistantPage.vue') },
        { path: 'me', name: 'me', component: () => import('./views/Me.vue') },
        { path: 'chat/:id', name: 'chat', component: () => import('./views/Chat.vue') },
        { path: 'discover', name: 'discover', component: () => import('./views/Discover.vue') },
        { path: 'discover/s/:id', name: 'share', component: () => import('./views/DiscoverItem.vue') },
        { path: 'discover/p/:id', name: 'post', component: () => import('./views/DiscoverItem.vue') },
        { path: 'tasks', name: 'tasks', component: () => import('./views/Tasks.vue') },
        { path: 'tasks/:id', name: 'task', component: () => import('./views/TaskEdit.vue') },
        { path: 'results', name: 'results', component: () => import('./views/Results.vue') },
        { path: 'approvals', name: 'approvals', component: () => import('./views/Approvals.vue') },
        { path: 'skills', name: 'skills', component: () => import('./views/Skills.vue') },
        { path: 'credentials', name: 'credentials', component: () => import('./views/Credentials.vue') },
        { path: 'overview', name: 'overview', component: () => import('./views/Overview.vue'), meta: { admin: true } },
        { path: 'usage', name: 'usage', component: () => import('./views/Usage.vue') },
        { path: 'keys', name: 'keys', component: () => import('./views/Keys.vue') },
        { path: 'egress', name: 'egress', component: () => import('./views/Egress.vue'), meta: { admin: true } },
        { path: 'codes', name: 'codes', component: () => import('./views/Codes.vue'), meta: { admin: true } },
        { path: 'devices', name: 'devices', component: () => import('./views/Devices.vue') },
        { path: 'settings', name: 'settings', component: () => import('./views/Settings.vue'), meta: { admin: true } },
        { path: 'users', name: 'users', component: () => import('./views/Users.vue'), meta: { admin: true } },
      ],
    },
    { path: '/:rest(.*)*', redirect: '/' },
  ],
})

router.beforeEach((to) => {
  if (to.meta.public) {
    if (!session.user) return true
    const next = to.query.next
    return typeof next === 'string' && /^\/(?!\/)/.test(next) ? next : { name: 'home' }
  }
  if (!session.user) return { name: 'login', query: to.fullPath === '/' ? {} : { next: to.fullPath } }
  if (to.meta.admin && session.user.role !== 'admin') return { name: 'home' }
  return true
})

// 服务端升级后，旧页面引用的脚本文件已不存在，点菜单会没有反应：整页打开目标地址，拿到新版本。
router.onError((e, to) => {
  if (!/dynamically imported module|importing a module|preload|module script/i.test(String(e?.message))) return
  const last = Number(sessionStorage.getItem('mobot.chunk-reload') ?? 0)
  if (Date.now() - last < 10_000) return
  sessionStorage.setItem('mobot.chunk-reload', String(Date.now()))
  location.assign(to.fullPath)
})
