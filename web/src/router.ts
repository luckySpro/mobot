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
        { path: 'chat/:id', name: 'chat', component: () => import('./views/Chat.vue') },
        { path: 'discover', name: 'discover', component: () => import('./views/Discover.vue') },
        { path: 'tasks', name: 'tasks', component: () => import('./views/Tasks.vue') },
        { path: 'tasks/:id', name: 'task', component: () => import('./views/TaskEdit.vue') },
        { path: 'results', name: 'results', component: () => import('./views/Results.vue') },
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
  if (to.meta.public) return session.user ? { name: 'home' } : true
  if (!session.user) return { name: 'login', query: to.fullPath === '/' ? {} : { next: to.fullPath } }
  if (to.meta.admin && session.user.role !== 'admin') return { name: 'home' }
  session.drawer = false
  return true
})
