<script setup lang="ts">
import { computed, onMounted } from 'vue'
import { useRouter } from 'vue-router'
import Icon from '../components/Icon.vue'
import { logout, session, setTheme } from '../session'
import { i18n, LANGS, setLang, t, tr, type Lang } from '../i18n'
import { fmtTokens, loadUsage, store } from '../store'

const router = useRouter()
const isAdmin = computed(() => session.user?.role === 'admin')
const u = computed(() => store.usage)
const ratio = computed(() => (u.value && u.value.total_granted > 0 ? Math.max(0, Math.min(1, u.value.balance / u.value.total_granted)) : 0))
onMounted(loadUsage)

const groups = computed(() => [
  { title: tr('助手的能力'), items: [
    { to: 'skills', icon: 'spark', label: t('skills') }, { to: 'credentials', icon: 'shield', label: t('credentials') }, { to: 'keys', icon: 'key', label: t('keys') },
  ] },
  ...(isAdmin.value ? [{ title: tr('管理（仅管理员可见）'), items: [
    { to: 'overview', icon: 'gauge', label: t('overview') }, { to: 'users', icon: 'users', label: tr('用户与兑换码') },
    { to: 'settings', icon: 'sliders', label: t('settings') }, { to: 'egress', icon: 'shield', label: t('egress') },
  ] }] : []),
])
async function signOut() {
  await logout()
  router.replace({ name: 'login' })
}
</script>

<template>
  <div class="page">
    <div class="chead">
      <RouterLink :to="{ name: 'home' }" class="round sm back" :aria-label="t('back')"><Icon name="back" /></RouterLink>
      <div class="t"><div class="n">{{ tr('设置') }}</div><div class="s">{{ session.user?.display_name || session.user?.username }} · {{ isAdmin ? t('admin') : t('member') }}</div></div>
    </div>
    <div class="pbody"><div class="in">
      <div class="group quota" :class="{ warn: u?.warn, out: u?.exhausted }">
        <div class="h"><span>{{ tr('平台额度剩余') }}</span><span>{{ u?.exhausted ? t('exhausted') : u?.warn ? t('low') : '' }}</span></div>
        <div class="v">{{ u ? fmtTokens(u.balance) : '—' }} <small>token</small></div>
        <div class="bar"><i :style="{ width: ratio * 100 + '%' }" /></div>
        <div class="h"><span>{{ tr('近 24 小时') }} {{ fmtTokens(u?.used_24h ?? 0) }}</span><span>{{ tr('自有 Key') }} {{ fmtTokens(u?.own_tokens_30d ?? 0) }}</span></div>
        <RouterLink :to="{ name: 'usage' }" class="btn pri">{{ tr('用量明细与充值') }}</RouterLink>
      </div>
      <template v-for="g in groups.slice(0, 1)" :key="g.title">
        <div class="gtitle">{{ g.title }}</div>
        <div class="group"><RouterLink v-for="i in g.items" :key="i.to" :to="{ name: i.to }" class="ln"><Icon :name="i.icon" :size="20" /><span>{{ i.label }}</span><Icon name="right" :size="18" /></RouterLink></div>
      </template>
      <div class="gtitle">{{ tr('偏好') }}</div>
      <div class="group">
        <div class="ln"><Icon :name="session.theme === 'dark' ? 'moon' : 'sun'" :size="20" /><span>{{ t('appearance') }}</span>
          <div class="seg"><button :class="{ on: session.theme === 'light' }" @click="setTheme('light')">{{ t('light') }}</button><button :class="{ on: session.theme === 'dark' }" @click="setTheme('dark')">{{ t('dark') }}</button></div>
        </div>
        <label class="ln"><Icon name="globe" :size="20" /><span>{{ t('language') }}</span>
          <select class="field" :value="i18n.lang" @change="setLang(($event.target as HTMLSelectElement).value as Lang)"><option v-for="l in LANGS" :key="l.id" :value="l.id">{{ l.label }}</option></select>
        </label>
        <RouterLink :to="{ name: 'devices' }" class="ln"><Icon name="phone" :size="20" /><span>{{ t('devices') }}</span><Icon name="right" :size="18" /></RouterLink>
      </div>
      <template v-for="g in groups.slice(1)" :key="g.title">
        <div class="gtitle">{{ g.title }}</div>
        <div class="group"><RouterLink v-for="i in g.items" :key="i.to" :to="{ name: i.to }" class="ln"><Icon :name="i.icon" :size="20" /><span>{{ i.label }}</span><Icon name="right" :size="18" /></RouterLink></div>
      </template>
      <button class="btn sec out" @click="signOut"><Icon name="out" :size="18" />{{ t('signout') }}</button>
    </div></div>
  </div>
</template>

<style scoped>
.round.sm { color:var(--text-2); }
.quota { padding:16px; display:flex; flex-direction:column; }
.h { display:flex; justify-content:space-between; gap:12px; font-size:13px; color:var(--text-3); }
.v { font-size:26px; font-weight:700; font-variant-numeric:tabular-nums; }
.v small { font-size:14px; font-weight:400; color:var(--text-3); }
.bar { height:6px; border-radius:3px; background:var(--line); overflow:hidden; margin:8px 0; }
.bar i { display:block; height:100%; background:var(--accent); border-radius:3px; }
.warn .bar i { background:var(--warn); }
.out .bar i { background:var(--danger); }
.quota .btn { margin-top:14px; align-self:flex-start; }
.ln { display:flex; align-items:center; gap:12px; min-height:52px; padding:8px 14px; color:var(--text); text-decoration:none; border-top:1px solid var(--line); }
.ln:first-child { border-top:0; }
a.ln:hover { background:var(--raise); }
.ln > span { flex:1; min-width:0; }
.ln svg { color:var(--text-3); }
.ln .field { width:auto; }
.btn.out { width:100%; height:46px; margin-top:4px; }
</style>
