<script setup lang="ts">
import { computed, watch } from 'vue'
import { useRouter } from 'vue-router'
import Icon from './Icon.vue'
import { logout, session, setTheme, toast } from '../session'
import { fmtTokens, loadUsage, store } from '../store'

const router = useRouter()
const isAdmin = computed(() => session.user?.role === 'admin')
const initial = computed(() => (session.user?.display_name || session.user?.username || '?').slice(0, 1).toUpperCase())
const ratio = computed(() => {
  const u = store.usage
  if (!u || u.total_granted <= 0) return 0
  return Math.max(0, Math.min(1, u.balance / u.total_granted))
})
watch(() => session.drawer, (open) => open && loadUsage())

const later = [
  { icon: 'box', label: '结果库' },
  { icon: 'spark', label: '技能' },
  { icon: 'clock', label: '定时任务' },
]
function soon(label: string) {
  toast(`${label}会在后续版本开放`)
}
async function signOut() {
  await logout()
  router.replace({ name: 'login' })
}
</script>

<template>
  <div v-if="session.drawer" class="scrim" @click="session.drawer = false" />
  <aside v-if="session.drawer" class="drawer" aria-label="菜单" @keydown.esc="session.drawer = false">
    <div class="who">
      <div class="round av">{{ initial }}</div>
      <div class="min">
        <div class="n">{{ session.user?.display_name || session.user?.username }}</div>
        <div class="r">{{ isAdmin ? '管理员' : '成员' }} · @{{ session.user?.username }}</div>
      </div>
      <button class="round sm" aria-label="关闭菜单" @click="session.drawer = false"><Icon name="close" /></button>
    </div>
    <RouterLink :to="{ name: 'usage' }" class="quota" :class="{ warn: store.usage?.warn, out: store.usage?.exhausted }">
      <div class="h"><span>平台额度</span><span>{{ store.usage?.exhausted ? '已用完' : store.usage?.warn ? '余额偏低' : '' }}</span></div>
      <div class="v">{{ store.usage ? fmtTokens(store.usage.balance) : '—' }} <small>token</small></div>
      <div class="bar"><i :style="{ width: ratio * 100 + '%' }" /></div>
      <div class="f"><span>近 24 小时 {{ fmtTokens(store.usage?.used_24h ?? 0) }}</span><span>自有 Key {{ fmtTokens(store.usage?.own_tokens_30d ?? 0) }}</span></div>
      <span class="buy">充值或兑换</span>
    </RouterLink>
    <nav class="nav">
      <RouterLink :to="{ name: 'discover' }" active-class="on"><Icon name="compass" /><span>发现</span></RouterLink>
      <button v-for="x in later" :key="x.label" @click="soon(x.label)"><Icon :name="x.icon" /><span>{{ x.label }}</span><span class="meta">即将上线</span></button>
      <RouterLink :to="{ name: 'usage' }" active-class="on"><Icon name="gauge" /><span>用量与充值</span></RouterLink>
      <RouterLink :to="{ name: 'keys' }" active-class="on"><Icon name="key" /><span>模型与密钥</span></RouterLink>
      <template v-if="isAdmin">
        <hr>
        <RouterLink :to="{ name: 'settings' }" active-class="on"><Icon name="sliders" /><span>设置中心</span><span class="tag">管理员</span></RouterLink>
        <RouterLink :to="{ name: 'users' }" active-class="on"><Icon name="users" /><span>用户管理</span><span class="tag">管理员</span></RouterLink>
        <RouterLink :to="{ name: 'codes' }" active-class="on"><Icon name="ticket" /><span>兑换码</span><span class="tag">管理员</span></RouterLink>
      </template>
      <hr>
      <RouterLink :to="{ name: 'devices' }" active-class="on"><Icon name="phone" /><span>我的设备</span></RouterLink>
      <button @click="setTheme(session.theme === 'dark' ? 'light' : 'dark')">
        <Icon :name="session.theme === 'dark' ? 'moon' : 'sun'" /><span>外观</span><span class="meta">{{ session.theme === 'dark' ? '深色' : '浅色' }}</span>
      </button>
      <button @click="signOut"><Icon name="out" /><span>退出登录</span></button>
    </nav>
  </aside>
</template>

<style scoped>
.scrim { position:fixed; inset:0; background:var(--scrim); z-index:5; }
.drawer { position:fixed; top:0; bottom:0; left:0; width:min(320px,84vw); background:var(--surface); z-index:6; display:flex; flex-direction:column; overflow:auto; }
.who { display:flex; gap:12px; align-items:center; padding:22px 12px 14px 20px; }
.who .min { flex:1; min-width:0; }
.av { width:48px; height:48px; background:var(--accent-soft); color:var(--accent); font-weight:600; }
.n { font-weight:600; font-size:17px; overflow:hidden; text-overflow:ellipsis; white-space:nowrap; }
.r { font-size:12px; color:var(--text-3); }
.quota { display:block; margin:4px 16px 14px; padding:14px; border-radius:16px; background:var(--raise); color:inherit; text-decoration:none; }
.quota .buy { display:block; margin-top:12px; height:38px; line-height:38px; text-align:center; border-radius:12px; background:var(--accent); color:var(--on-accent); font-weight:600; font-size:14px; }
.quota.warn .bar i { background:var(--warn); }
.quota.out .bar i { background:var(--danger); }
.quota .h { display:flex; justify-content:space-between; font-size:13px; color:var(--text-3); }
.quota .v { font-size:22px; font-weight:600; margin:4px 0 8px; font-variant-numeric:tabular-nums; }
.quota .v small { font-size:13px; color:var(--text-3); font-weight:400; }
.bar { height:6px; border-radius:3px; background:var(--line); overflow:hidden; }
.bar i { display:block; height:100%; background:var(--accent); border-radius:3px; }
.quota .f { display:flex; justify-content:space-between; font-size:12px; color:var(--text-3); margin-top:8px; }
.nav { padding:4px 8px 20px; display:flex; flex-direction:column; }
.nav > button, .nav > a { width:100%; display:flex; align-items:center; gap:14px; padding:12px; border-radius:12px; text-align:left; color:var(--text-2); text-decoration:none; }
.nav .on { background:var(--accent-soft); color:var(--accent); }
.nav span:not(.meta):not(.tag) { flex:1; }
.nav .meta { font-size:12px; color:var(--text-3); }
.nav hr { border:0; border-top:1px solid var(--line); margin:8px 12px; }
</style>
