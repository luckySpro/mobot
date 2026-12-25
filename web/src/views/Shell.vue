<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import Icon from '../components/Icon.vue'
import Mascot from '../components/Mascot.vue'
import AssistantAvatar from '../components/AssistantAvatar.vue'
import AssistantForm from '../components/AssistantForm.vue'
import { get } from '../api'
import { session, toast } from '../session'
import { fmtTokens, loadAssistants, loadConvs, loadPending, loadUsage, relTime, stateText, store, sysText } from '../store'
import { isDesktop } from '../desktop'
import { payLabel, t, tr } from '../i18n'
import type { SearchHit } from '../api/types/SearchHit'

const route = useRoute()
const router = useRouter()
const isHome = computed(() => route.name === 'home')
const TABS = [
  { name: 'home', icon: 'chat', label: tr('助手'), match: ['home'] },
  { name: 'results', icon: 'box', label: tr('结果'), match: ['results', 'tasks'] },
  { name: 'discover', icon: 'compass', label: t('discover'), match: ['discover', 'share', 'post'] },
]
const showTabs = computed(() => TABS.some((x) => x.match.includes(String(route.name))))
const initial = computed(() => (session.user?.display_name || session.user?.username || '?').slice(0, 1).toUpperCase())
const topicId = computed(() => (route.name === 'chat' ? Number(route.params.id) : null))
/** 当前高亮的助手：打开它的旧话题时也算。 */
const activeId = computed(() => {
  if (String(route.name).startsWith('assistant')) return Number(route.params.id)
  return store.convs.find((c) => c.id === topicId.value)?.assistant_id ?? null
})
const subs = computed(() => store.convs.filter((c) => c.assistant_id == null))
/** 换页时重建页面；打开或关闭助手表单、发现页里换筛选不算换页。 */
const pageKey = computed(() => {
  if (route.name === 'discover') return route.path
  const { form: _, ...q } = route.query
  return route.path + JSON.stringify(q)
})

const form = computed(() => {
  const v = route.query.form
  return typeof v !== 'string' ? null : { id: v === 'new' ? null : Number(v) }
})
const openForm = () => router.push({ path: route.path, query: { ...route.query, form: 'new' } })
function closeForm() {
  const { form: _, ...q } = route.query
  router.replace({ path: route.path, query: q })
}

/** 列表预览去掉 Markdown 记号。 */
function plain(s: string | null) {
  return (s ?? '').replace(/```[\s\S]*?```/g, tr('[代码]')).replace(/[*#`>]/g, '').replace(/^\s*[-\d.)]+\s+/gm, '').replace(/\s+/g, ' ').trim()
}

// ---- 搜索 ----
const q = ref('')
const searching = ref(false)
const searchEl = ref<HTMLInputElement>()
const hits = ref<SearchHit[] | null>(null)
const kw = computed(() => q.value.trim())
const nameHits = computed(() => {
  const k = kw.value.toLowerCase()
  return store.assistants.filter((a) => (sysText(a.name) + ' ' + a.duty).toLowerCase().includes(k))
})
let timer: number | undefined
watch(kw, (k) => {
  clearTimeout(timer)
  hits.value = null
  if (!k) return
  timer = window.setTimeout(async () => {
    const r = await get<SearchHit[]>(`/search?q=${encodeURIComponent(k)}`).catch(() => {
      toast(tr('搜索失败'))
      return []
    })
    if (k === kw.value) hits.value = r
  }, 250)
})
function openSearch() {
  searching.value = true
  nextTick(() => searchEl.value?.focus())
}
function endSearch() {
  searching.value = false
  q.value = ''
}
const hitTo = (h: SearchHit) => {
  if (h.run_id) return { name: 'results', query: { task: h.task_id, run: h.run_id } }
  const a = store.assistants.find((x) => x.conversation_id === h.conversation_id)
  return a ? { name: 'assistant', params: { id: a.id } } : { name: 'chat', params: { id: h.conversation_id } }
}
watch(() => route.path, endSearch)

// 状态角标靠轮询更新；页面不可见时停下。
let poll: number | undefined
let pendingPoll: number | undefined
function refresh() {
  if (document.visibilityState === 'visible') {
    loadAssistants().catch(() => {})
    loadPending()
  }
}
onMounted(() => {
  loadConvs().catch(() => toast(tr('加载失败')))
  loadUsage()
  poll = window.setInterval(refresh, 15_000)
  loadPending()
  // 桌面端窗口藏到托盘后也要更新角标、发通知。
  if (isDesktop()) pendingPoll = window.setInterval(() => document.visibilityState !== 'visible' && loadPending(), 30_000)
  document.addEventListener('visibilitychange', refresh)
})
onUnmounted(() => {
  clearInterval(poll)
  clearInterval(pendingPoll)
  clearTimeout(timer)
  document.removeEventListener('visibilitychange', refresh)
})
</script>

<template>
  <div class="stage" :class="{ detail: !isHome, tabbed: showTabs }">
    <section class="list">
      <div class="top" :class="{ searching }">
        <RouterLink :to="{ name: 'me' }" class="round me m" :aria-label="tr('设置')">{{ initial }}</RouterLink>
        <h1 class="m">{{ tr('助手') }}</h1>
        <label class="search"><Icon name="search" :size="18" /><input ref="searchEl" v-model="q" type="search" :placeholder="tr('搜索助手、对话和结果')" :aria-label="tr('搜索助手、对话和结果')" @keydown.esc="endSearch"></label>
        <button class="round sm m find" :aria-label="t('search')" @click="openSearch"><Icon name="search" /></button>
        <RouterLink v-if="store.pending" :to="{ name: 'approvals' }" class="round sm bell" :aria-label="tr('{0} 项等你确认', store.pending)"><Icon name="bell" /><span class="badge">{{ store.pending }}</span></RouterLink>
        <button class="round sm add" :aria-label="tr('新建助手')" @click="openForm"><Icon name="plus" /></button>
        <button class="cancel" @click="endSearch">{{ t('cancel') }}</button>
      </div>
      <nav class="nav">
        <RouterLink v-for="x in TABS.slice(1)" :key="x.name" :to="{ name: x.name }" :class="{ on: x.match.includes(String(route.name)) }"><Icon :name="x.icon" :size="20" />{{ x.label }}</RouterLink>
      </nav>
      <div v-if="kw" class="rows">
        <RouterLink v-for="a in nameHits" :key="a.id" :to="{ name: 'assistant', params: { id: a.id } }" class="row"><AssistantAvatar :a="a" :size="36" /><span class="g"><b>{{ sysText(a.name) }}</b></span></RouterLink>
        <RouterLink v-for="(h, i) in hits ?? []" :key="i" :to="hitTo(h)" class="row">
          <Icon :name="h.run_id ? 'box' : 'chat'" :size="20" class="hi" />
          <span class="g"><span class="n"><b>{{ sysText(h.title) }}</b><time>{{ relTime(h.created_at) }}</time></span><p class="two">{{ plain(h.snippet) }}</p></span>
        </RouterLink>
        <p v-if="!hits" class="none">{{ tr('正在搜索…') }}</p>
        <p v-else-if="!hits.length && !nameHits.length" class="none">{{ tr('没有找到“{0}”', kw) }}</p>
      </div>
      <div v-else class="rows">
        <RouterLink v-for="a in store.assistants" :key="a.id" :to="{ name: 'assistant', params: { id: a.id } }" class="row" :class="{ on: activeId === a.id }">
          <AssistantAvatar :a="a" />
          <span class="g">
            <span class="n"><b>{{ sysText(a.name) }}</b><time>{{ relTime(a.updated_at) }}</time></span>
            <p :class="a.state">{{ stateText(a) || plain(a.last_message) || a.duty || tr('还没有消息') }}</p>
          </span>
        </RouterLink>
        <template v-if="subs.length">
          <div class="sec">{{ tr('我的订阅') }}</div>
          <RouterLink v-for="c in subs" :key="c.id" :to="{ name: 'chat', params: { id: c.id } }" class="row" :class="{ on: topicId === c.id }">
            <Mascot name="yun" :size="48" />
            <span class="g">
              <span class="n"><b>{{ sysText(c.title) }}</b><time>{{ relTime(c.updated_at) }}</time></span>
              <p><span v-if="c.pay_mode" class="pay" :data-pay="c.pay_mode">{{ payLabel(c.pay_mode) }}</span> {{ plain(c.last_message) || tr('还没有消息') }}</p>
            </span>
          </RouterLink>
        </template>
      </div>
      <RouterLink :to="{ name: 'me' }" class="foot">
        <span class="round me">{{ initial }}</span>
        <span class="g"><b>{{ session.user?.display_name || session.user?.username }}</b><small>{{ store.usage ? tr('剩余 {0} token', fmtTokens(store.usage.balance)) : ' ' }}</small></span>
        <Icon name="sliders" :size="20" />
      </RouterLink>
    </section>
    <section class="detail-pane"><RouterView :key="pageKey" /></section>
    <nav v-if="showTabs" class="tabs">
      <RouterLink v-for="x in TABS" :key="x.name" :to="{ name: x.name }" :class="{ on: x.match.includes(String(route.name)) }"><Icon :name="x.icon" />{{ x.label }}</RouterLink>
    </nav>
    <AssistantForm v-if="form" :key="String(form.id)" :id="form.id" @close="closeForm" />
  </div>
</template>

<style scoped>
.stage { height:100%; display:grid; grid-template-columns:minmax(0,1fr); grid-template-rows:minmax(0,1fr) auto; }
.list, .detail-pane { min-width:0; min-height:0; display:flex; flex-direction:column; }
.detail-pane { display:none; }
.stage.detail .list { display:none; }
.stage.detail .detail-pane { display:block; }
.g { flex:1; min-width:0; }
.top { display:flex; align-items:center; gap:4px; padding:calc(12px + var(--sat)) 12px 8px 16px; }
.top h1 { flex:1; font-size:22px; font-weight:700; padding-left:8px; }
.bell { position:relative; color:var(--accent); }
.bell .badge { position:absolute; top:1px; right:1px; min-width:18px; height:18px; font-size:11px; padding:0 5px; }
.me { font-weight:600; color:var(--text-2); text-decoration:none; }
.search { flex:1; min-width:0; height:40px; border-radius:20px; background:var(--raise); display:none; align-items:center; gap:8px; padding:0 14px; color:var(--text-3); }
.search input { flex:1; min-width:0; width:0; background:none; border:0; outline:none; color:var(--text); font-size:14px; appearance:none; }
.search:focus-within { outline:2px solid var(--accent); }
.cancel { display:none; padding:8px; color:var(--accent); font-size:14px; font-weight:600; flex:none; }
.top.searching .search { display:flex; }
.top.searching .cancel { display:block; }
.top.searching > .m, .top.searching > .add { display:none; }
.nav, .foot { display:none; }
.rows { flex:1; overflow:auto; padding:0 8px 16px; }
.row { display:flex; gap:12px; align-items:center; padding:11px 12px; border-radius:14px; color:inherit; text-decoration:none; }
.n { display:flex; gap:8px; align-items:baseline; }
.row b { flex:1; min-width:0; font-weight:600; font-size:16px; white-space:nowrap; overflow:hidden; text-overflow:ellipsis; }
time { flex:none; font-size:12px; color:var(--text-3); }
.row p { font-size:14px; color:var(--text-3); white-space:nowrap; overflow:hidden; text-overflow:ellipsis; }
.row p.two { white-space:normal; display:-webkit-box; -webkit-line-clamp:2; -webkit-box-orient:vertical; overflow-wrap:anywhere; font-size:13px; }
.row p.working { color:var(--accent); }
.row p.failed { color:var(--danger); }
.hi { color:var(--text-3); align-self:flex-start; margin-top:3px; }
.sec { font-size:13px; color:var(--text-3); padding:14px 12px 6px; }
.none { text-align:center; color:var(--text-3); padding:32px 16px; overflow-wrap:anywhere; }
.tabs { display:flex; border-top:1px solid var(--line); background:var(--surface); padding:6px 12px calc(6px + var(--sab)); }
.tabs a { flex:1; display:flex; flex-direction:column; align-items:center; gap:2px; padding:4px; font-size:12px; color:var(--text-3); text-decoration:none; }
.tabs a.on { color:var(--accent); font-weight:600; }
/* 底部已有标签栏，页面不必再留出大片空白 */
.tabbed .detail-pane :deep(.pbody) { padding-bottom:24px; }
@media (min-width:900px) {
  .stage { grid-template-columns:320px minmax(0,1fr); }
  .stage .list, .stage.detail .list { display:flex; border-right:1px solid var(--line); }
  .stage .detail-pane { display:block; }
  .top .m, .tabs { display:none; }
  .top .search { display:flex; }
  .top.searching > .add { display:grid; }
  .top.searching .cancel { display:none; }
  .nav { display:block; padding:4px 8px 10px; margin-bottom:8px; border-bottom:1px solid var(--line); }
  .nav a { display:flex; align-items:center; gap:12px; height:42px; padding:0 12px; border-radius:12px; color:var(--text-2); text-decoration:none; }
  .nav a.on, .row.on { background:var(--raise); }
  .nav a:hover, .row:hover { background:var(--raise); }
  .foot { display:flex; align-items:center; gap:12px; padding:10px 16px calc(10px + var(--sab)); border-top:1px solid var(--line); color:var(--text-3); text-decoration:none; }
  .foot b { display:block; color:var(--text); font-size:14px; font-weight:600; white-space:nowrap; overflow:hidden; text-overflow:ellipsis; }
  .foot small { font-size:13px; }
}
</style>
