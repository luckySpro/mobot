<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useRouter } from 'vue-router'
import Icon from '../components/Icon.vue'
import { logout, session, setTheme } from '../session'
import { i18n, LANGS, setLang, t, tr, type Lang } from '../i18n'
import { errText, fmtTokens, loadUsage, store } from '../store'
import { toast } from '../session'
import { post } from '../api'
import { isDesktop } from '../desktop'
import { disablePush, enablePush, needsHomeScreen, pushState, type PushState } from '../push'
import type { PushInfo } from '../api/types/PushInfo'

const router = useRouter()
const isAdmin = computed(() => session.user?.role === 'admin')
const u = computed(() => store.usage)
const ratio = computed(() => (u.value && u.value.total_granted > 0 ? Math.max(0, Math.min(1, u.value.balance / u.value.total_granted)) : 0))
onMounted(loadUsage)

// ---- 通知 ----
const push = ref<PushState | null>(null)
const pushInfo = ref<PushInfo | null>(null)
const pushBusy = ref(false)
const desktop = isDesktop()
async function loadPush() {
  const r = await pushState()
  push.value = r.state
  pushInfo.value = r.info
}
onMounted(loadPush)
const pushText = computed(() => {
  if (desktop) return tr('桌面端用系统通知提醒你，托盘上显示待确认数')
  switch (push.value) {
    case 'on': return tr('这台设备会收到审批和结果通知')
    case 'off': return tr('开启后，任务等你确认或有新结果时提醒你')
    case 'denied': return tr('浏览器拒绝了通知，请在浏览器的网站设置里允许')
    case 'disabled': return tr('管理员没有开启网页推送')
    case 'unsupported': return needsHomeScreen() ? tr('iPhone 需要先用 Safari“添加到主屏幕”，再从主屏幕打开') : tr('这个浏览器不支持网页推送')
    default: return ''
  }
})
async function togglePush() {
  pushBusy.value = true
  try {
    if (push.value === 'on') {
      await disablePush()
      toast(tr('已关闭这台设备的通知'))
    } else if (pushInfo.value) {
      await enablePush(pushInfo.value.public_key)
      toast(tr('已开启通知'))
    }
  } catch (e) {
    toast(e instanceof Error && e.message === 'denied' ? tr('没有得到通知权限') : errText(e, tr('开启失败')))
  } finally {
    pushBusy.value = false
    loadPush()
  }
}
async function testPush() {
  try {
    const r = await post<{ delivered: number }>('/push/test')
    toast(r.delivered ? tr('已发送到 {0} 台设备', r.delivered) : tr('没有送达，请检查是否已开启通知'))
  } catch (e) {
    toast(errText(e))
  }
}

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
        <div class="ln"><Icon name="bell" :size="20" /><span>{{ tr('通知') }}<small class="sub">{{ pushText }}</small></span>
          <template v-if="!desktop && (push === 'on' || push === 'off')">
            <button v-if="push === 'on'" class="btn sec sm" @click="testPush">{{ tr('测试') }}</button>
            <button class="btn sm" :class="push === 'on' ? 'sec' : 'pri'" :disabled="pushBusy" @click="togglePush">{{ push === 'on' ? tr('关闭') : tr('开启') }}</button>
          </template>
        </div>
        <RouterLink :to="{ name: 'approvals' }" class="ln"><Icon name="check" :size="20" /><span>{{ tr('审批') }}</span><span v-if="store.pending" class="badge">{{ store.pending }}</span><Icon name="right" :size="18" /></RouterLink>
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
.ln .sub { display:block; font-size:12px; color:var(--text-3); }
.ln > span.badge { flex:none; }
.btn.sm { height:34px; padding:0 12px; font-size:13px; }
.btn.out { width:100%; height:46px; margin-top:4px; }
</style>
