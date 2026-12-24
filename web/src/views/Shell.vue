<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import Icon from '../components/Icon.vue'
import Mascot from '../components/Mascot.vue'
import Drawer from '../components/Drawer.vue'
import { session, toast } from '../session'
import { loadConvs, loadUsage, newConversation, relTime, schedText, store, sysText } from '../store'
import { HttpError } from '../api'
import { payLabel, t, tr } from '../i18n'

const route = useRoute()
const router = useRouter()
// 手机单栏：首页显示会话列表，其他路由显示详情。
const detailOpen = computed(() => route.name !== 'home')
const initial = computed(() => (session.user?.display_name || session.user?.username || '?').slice(0, 1).toUpperCase())
const currentId = computed(() => (route.name === 'chat' ? Number(route.params.id) : null))

async function create() {
  try {
    const c = await newConversation()
    router.push({ name: 'chat', params: { id: c.id } })
  } catch (e) {
    toast(e instanceof HttpError ? e.message : tr('新建会话失败'))
  }
}

/** 点置顶的小墨：打开最近的会话，没有就新建。 */
function openMo() {
  const c = store.convs.find((x) => x.assistant === 'mo')
  if (c) router.push({ name: 'chat', params: { id: c.id } })
  else create()
}

/** 列表预览去掉 Markdown 记号。 */
function plain(s: string | null) {
  return (s ?? '').replace(/```[\s\S]*?```/g, tr('[代码]')).replace(/[*#`>]/g, '').replace(/^\s*[-\d.)]+\s+/gm, '').replace(/\s+/g, ' ').trim()
}

const q = ref('')
const convs = computed(() => {
  const kw = q.value.trim().toLowerCase()
  if (!kw) return store.convs
  return store.convs.filter((c) => (sysText(c.title) + ' ' + (c.last_message ?? '')).toLowerCase().includes(kw))
})

onMounted(() => {
  loadConvs().catch(() => toast(tr('加载失败')))
  loadUsage()
})
</script>

<template>
  <div class="stage" :class="{ detail: detailOpen }">
    <section class="list">
      <div class="top">
        <button class="round me" :aria-label="tr('打开菜单')" @click="session.drawer = true">{{ initial }}</button>
        <label class="search topsearch"><Icon name="search" :size="18" /><input v-model="q" :placeholder="t('search')" :aria-label="t('search')"></label>
        <div class="tools">
          <button class="round grid" :aria-label="tr('更多功能')" @click="session.drawer = true"><Icon name="grid" /></button>
          <button class="round" :aria-label="tr('新建会话')" @click="create"><Icon name="plus" /></button>
        </div>
      </div>
      <div class="pins">
        <button class="pin" @click="openMo"><Mascot name="mo" :size="84" />{{ tr('小墨') }}</button>
      </div>
      <div class="convs">
        <RouterLink
          v-for="c in convs" :key="c.id" :to="{ name: 'chat', params: { id: c.id } }" class="conv"
          :class="{ on: currentId === c.id, sub: c.kind === 'subscription' }" :data-pay="c.pay_mode ?? undefined"
        >
          <span class="av">
            <Mascot :name="c.kind === 'subscription' ? 'yun' : 'mo'" :size="52" />
            <span v-if="c.kind !== 'chat'" class="kb" :class="c.kind"><Icon :name="c.kind === 'task' ? 'clock' : 'share'" :size="12" /></span>
          </span>
          <div class="body">
            <div class="row1"><div class="name">{{ sysText(c.title) }}</div><div class="time">{{ relTime(c.updated_at) }}</div></div>
            <div class="last">
              <span v-if="c.kind === 'subscription'" class="pay">{{ payLabel(c.pay_mode) }}</span>
              <span v-else-if="c.kind === 'task' && c.schedule_text" class="tag">{{ schedText(c.schedule_text) }}</span>
              <span class="lt">{{ plain(c.last_message) || tr('还没有消息') }}</span>
            </div>
          </div>
        </RouterLink>
        <p v-if="q && !convs.length" class="none">{{ tr('没有找到“{0}”', q) }}</p>
        <div v-if="store.convsLoaded && !store.convs.length" class="none">
          <p>{{ tr('还没有会话') }}</p>
          <button class="btn pri" @click="create"><Icon name="plus" :size="18" />{{ tr('和小墨聊聊') }}</button>
        </div>
      </div>
      <div class="dock">
        <button class="round" :aria-label="tr('更多功能')" @click="session.drawer = true"><Icon name="grid" /></button>
        <label class="search"><Icon name="search" /><input v-model="q" :placeholder="tr('搜索会话和结果')" :aria-label="tr('搜索会话和结果')"></label>
      </div>
    </section>
    <section class="detail-pane"><RouterView :key="route.fullPath" /></section>
    <Drawer />
  </div>
</template>

<style scoped>
.stage { height:100%; display:grid; grid-template-columns:minmax(0,1fr); }
.list, .detail-pane { min-width:0; height:100%; display:flex; flex-direction:column; position:relative; }
.detail-pane { display:none; }
.stage.detail .list { display:none; }
.stage.detail .detail-pane { display:flex; }
@media (min-width:900px) {
  .stage { grid-template-columns:380px minmax(0,1fr); }
  .stage .list, .stage.detail .list { display:flex; border-right:1px solid var(--line); }
  .stage .detail-pane { display:flex; }
}
.top { display:flex; align-items:center; justify-content:space-between; gap:8px; padding:calc(14px + var(--sat)) 18px 6px; }
.me { font-weight:600; }
.tools { display:flex; gap:8px; }
.search { flex:1; height:52px; border-radius:26px; background:var(--raise); display:flex; align-items:center; gap:10px; padding:0 18px; color:var(--text-3); }
.topsearch { display:none; }
.pins { display:flex; justify-content:center; gap:44px; padding:26px 0 22px; }
.pin { display:flex; flex-direction:column; align-items:center; gap:10px; color:var(--text-2); font-size:14px; }
.convs { flex:1; overflow:auto; padding:4px 0 calc(100px + var(--sab)); }
.conv { position:relative; display:flex; gap:14px; align-items:center; padding:12px 18px; color:inherit; text-decoration:none; }
.conv .body { flex:1; min-width:0; }
.conv .row1 { display:flex; justify-content:space-between; align-items:baseline; gap:8px; }
.conv .name { font-weight:600; font-size:16px; white-space:nowrap; overflow:hidden; text-overflow:ellipsis; min-width:0; }
.conv .time { font-size:12px; color:var(--text-3); flex:none; }
.none { text-align:center; color:var(--text-3); padding:32px 16px; display:flex; flex-direction:column; align-items:center; gap:12px; }
.conv .last { color:var(--text-3); font-size:14px; display:flex; gap:6px; align-items:center; min-width:0; }
.conv .last .lt { white-space:nowrap; overflow:hidden; text-overflow:ellipsis; min-width:0; }
.conv .last .tag, .conv .last .pay { flex:none; }
.conv.sub::before { content:""; position:absolute; left:0; top:12px; bottom:12px; width:3px; border-radius:0 3px 3px 0; background:var(--p); }
.av { position:relative; flex:none; }
.kb { position:absolute; right:-2px; bottom:-2px; width:20px; height:20px; border-radius:50%; display:grid; place-items:center; background:var(--accent); color:var(--on-accent); border:2px solid var(--bg); }
.kb.subscription { background:var(--p); }
.search input { flex:1; min-width:0; width:0; background:none; border:0; outline:none; color:var(--text); font:inherit; }
.dock { position:absolute; left:0; right:0; bottom:0; padding:12px 18px calc(22px + var(--sab)); display:flex; gap:12px; background:linear-gradient(transparent,var(--bg) 35%); }
.dock .round { width:52px; height:52px; }
@media (max-width:899px) { .grid { display:none; } }
@media (min-width:900px) {
  .dock { display:none; }
  .topsearch { display:flex; height:40px; margin:0 4px; border-radius:20px; font-size:14px; padding:0 14px; }
  .top .round { width:40px; height:40px; }
  .pins { padding:18px 0 14px; }
  .convs { padding-bottom:16px; }
  .conv { margin:0 8px; border-radius:14px; }
  .conv.on { background:var(--raise); }
}
</style>
