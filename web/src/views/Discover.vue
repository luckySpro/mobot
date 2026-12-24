<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useRouter } from 'vue-router'
import Icon from '../components/Icon.vue'
import Mascot from '../components/Mascot.vue'
import { get, post, put } from '../api'
import { errText, fmtTokens, loadConvs, schedText, store, sysText } from '../store'
import { session, toast } from '../session'
import { payLabel, t, tr } from '../i18n'
import type { DiscoverPage } from '../api/types/DiscoverPage'
import type { Share } from '../api/types/Share'
import type { Conversation } from '../api/types/Conversation'
import type { Task } from '../api/types/Task'

const router = useRouter()
const page = ref<DiscoverPage | null>(null)
const cat = ref(tr('全部'))
const pays = ref<Set<string>>(new Set(['platform', 'split', 'owner']))
const sort = ref<'hot' | 'new' | 'cheap'>('hot')
const q = ref('')
const isAdmin = computed(() => session.user?.role === 'admin')
const name = computed(() => session.user?.display_name || session.user?.username || '')
const greeting = computed(() => {
  const h = new Date().getHours()
  return h < 5 ? tr('夜深了') : h < 11 ? tr('早上好') : h < 13 ? tr('中午好') : h < 18 ? tr('下午好') : tr('晚上好')
})
const mascots = ['yun', 'yin', 'ye', 'zi', 'mo']
const mascotFor = (s: Share) => mascots[(page.value?.categories.indexOf(s.category) ?? 0) % mascots.length] || 'mo'

async function load() {
  page.value = await get<DiscoverPage>('/discover')
}
onMounted(() => {
  load().catch(() => toast(tr('加载失败')))
  if (!store.convsLoaded) loadConvs().catch(() => {})
})

/** 订阅一次每人大约要花多少：按出钱方式估算。 */
function perHead(s: Share): number | null {
  if (s.avg_cost == null) return null
  if (s.pay_mode === 'platform') return 0
  if (s.pay_mode === 'owner') return s.mine ? s.avg_cost : 0
  const n = s.subscribers + 1 + (s.subscribed || s.mine ? 0 : 1)
  return Math.ceil(s.avg_cost / n)
}
const counts = computed(() => {
  const m: Record<string, number> = {}
  for (const s of page.value?.items ?? []) m[s.category] = (m[s.category] ?? 0) + 1
  return m
})
const shown = computed(() => {
  let xs = (page.value?.items ?? []).filter((s) => (cat.value === tr('全部') || s.category === cat.value) && pays.value.has(s.pay_mode))
  const kw = q.value.trim().toLowerCase()
  if (kw) xs = xs.filter((s) => (s.title + s.description + s.owner).toLowerCase().includes(kw))
  const cost = (s: Share) => perHead(s) ?? Number.MAX_SAFE_INTEGER
  return [...xs].sort((a, b) =>
    sort.value === 'hot' ? b.subscribers - a.subscribers : sort.value === 'new' ? b.created_at.localeCompare(a.created_at) : cost(a) - cost(b),
  )
})
function togglePay(p: string) {
  const s = new Set(pays.value)
  if (s.has(p) && s.size > 1) s.delete(p)
  else s.add(p)
  pays.value = s
}

async function subscribe(s: Share) {
  try {
    const c = await post<Conversation>(`/shares/${s.id}/subscribe`)
    await loadConvs()
    toast(tr('已订阅“{0}”', s.title))
    router.push({ name: 'chat', params: { id: c.id } })
  } catch (e) {
    toast(errText(e, tr('订阅失败')))
  }
}
function openSub(s: Share) {
  const c = store.convs.find((x) => x.share_id === s.id)
  if (c) router.push({ name: 'chat', params: { id: c.id } })
}
async function copy(s: Share) {
  try {
    const x = await post<Task>(`/shares/${s.id}/copy`)
    loadConvs()
    toast(tr('已复制成你的任务，改好后记得启用'))
    router.push({ name: 'task', params: { id: x.id } })
  } catch (e) {
    toast(errText(e, tr('复制失败')))
  }
}
async function adminSet(s: Share, payMode: string | null, enabled: boolean) {
  try {
    const x = await put<Share>(`/admin/shares/${s.id}`, { pay_mode: payMode, enabled, category: null })
    Object.assign(s, x)
    toast(tr('已更新'))
  } catch (e) {
    toast(errText(e, tr('更新失败')))
  }
}
</script>

<template>
  <div class="page disc">
    <div class="sky" aria-hidden="true">
      <svg viewBox="0 0 400 220" preserveAspectRatio="xMidYMax slice">
        <path class="m1" d="M0 170 L40 140 L75 158 L120 108 L170 150 L205 128 L250 160 L300 112 L345 150 L400 126 V220 H0Z" />
        <path class="m2" d="M0 196 L55 168 L110 186 L160 160 L215 188 L270 166 L330 190 L400 170 V220 H0Z" />
      </svg>
      <span class="moon" />
    </div>
    <div class="bar">
      <RouterLink :to="{ name: 'home' }" class="round sm back" :aria-label="t('back')"><Icon name="back" /></RouterLink>
      <span class="sp" />
      <RouterLink :to="{ name: 'tasks' }" class="btn sec"><Icon name="share" :size="16" />{{ tr('分享我的任务') }}</RouterLink>
    </div>
    <div class="scroll">
      <header class="hello">
        <h1>{{ tr('{0}，{1}', greeting, name) }}</h1>
        <p>{{ tr('订阅别人分享的能力，到点自动收到结果；同一次运行发给所有人，不重复花算力。') }}</p>
      </header>
      <div class="dcats">
        <button :class="{ on: cat === tr('全部') }" @click="cat = tr('全部')">{{ tr('全部') }} <small>{{ page?.items.length ?? 0 }}</small></button>
        <button v-for="c in page?.categories ?? []" :key="c" :class="{ on: cat === c }" @click="cat = c">{{ sysText(c) }} <small>{{ counts[c] ?? 0 }}</small></button>
      </div>
      <div class="dtools">
        <button v-for="p in ['platform', 'split', 'owner']" :key="p" class="pay" :data-pay="p" :class="{ off: !pays.has(p) }" @click="togglePay(p)">{{ payLabel(p) }}</button>
        <span class="sp" />
        <div class="seg">
          <button :class="{ on: sort === 'hot' }" @click="sort = 'hot'">{{ tr('最热') }}</button>
          <button :class="{ on: sort === 'new' }" @click="sort = 'new'">{{ tr('最新') }}</button>
          <button :class="{ on: sort === 'cheap' }" @click="sort = 'cheap'">{{ tr('最省') }}</button>
        </div>
      </div>
      <div class="searchrow"><Icon name="search" :size="18" /><input v-model="q" :placeholder="t('search')" :aria-label="tr('搜索能力')"></div>
      <p v-if="!page" class="empty">{{ tr('加载中…') }}</p>
      <div v-else-if="!shown.length" class="empty">
        <p>{{ page.items.length ? tr('没有符合条件的能力') : tr('还没有人分享能力。') }}</p>
        <p v-if="!page.items.length" class="muted">{{ tr('在“定时任务”里打开一个任务，点“分享”，它就会出现在这里。') }}</p>
      </div>
      <div class="shares">
        <article v-for="s in shown" :key="s.id" class="share" :data-pay="s.pay_mode" :class="{ off: !s.enabled }">
          <div class="sh">
            <Mascot :name="mascotFor(s)" :size="44" />
            <div class="t"><div class="n">{{ s.title }}</div><div class="by">{{ s.owner }} · {{ schedText(s.schedule_text) }}</div></div>
            <span class="cat">{{ sysText(s.category) }}</span>
          </div>
          <p v-if="s.description">{{ s.description }}</p>
          <div class="sf">
            <span class="pay">{{ payLabel(s.pay_mode) }}</span>
            <span class="cost">
              <template v-if="perHead(s) === 0"><b>{{ tr('免费') }}</b></template>
              <template v-else-if="perHead(s) != null">{{ tr('约') }} <b>{{ fmtTokens(perHead(s)!) }}</b> {{ tr('token/次') }}</template>
              <template v-else>{{ tr('还没运行过') }}</template>
              · {{ s.subscribers }} {{ tr('人订阅') }}
            </span>
            <button v-if="s.mine" class="sub done" @click="router.push({ name: 'task', params: { id: s.task_id } })">{{ tr('我的') }}</button>
            <button v-else-if="s.subscribed" class="sub done" @click="openSub(s)">{{ tr('已订阅') }}</button>
            <button v-else class="sub" :disabled="!s.enabled" @click="subscribe(s)">{{ tr('订阅') }}</button>
          </div>
          <div class="ops">
            <button v-if="!s.mine" class="lnk" @click="copy(s)"><Icon name="copy" :size="14" />{{ tr('复制成我的任务') }}</button>
            <template v-if="isAdmin">
              <span class="sp" />
              <select class="mini" :value="s.pay_mode_override ? s.pay_mode : ''" :aria-label="tr('出钱方式')" @change="adminSet(s, ($event.target as HTMLSelectElement).value || null, s.enabled)">
                <option value="">{{ tr('跟随默认（{0}）', payLabel(page?.default_pay_mode)) }}</option>
                <option value="split">{{ payLabel('split') }}</option>
                <option value="owner">{{ payLabel('owner') }}</option>
                <option value="platform">{{ payLabel('platform') }}</option>
              </select>
              <button class="lnk" @click="adminSet(s, s.pay_mode_override ? s.pay_mode : null, !s.enabled)">{{ s.enabled ? tr('下架') : tr('上架') }}</button>
            </template>
          </div>
        </article>
      </div>
    </div>
  </div>
</template>

<style scoped>
.disc { position:relative; overflow:hidden; }
.sky { position:absolute; inset:0 0 auto 0; height:260px; pointer-events:none; background:radial-gradient(120% 80% at 80% 0%, var(--accent-soft), transparent 70%); }
.sky svg { position:absolute; left:0; right:0; bottom:0; width:100%; height:130px; }
.sky .m1 { fill:var(--accent); opacity:.07; }
.sky .m2 { fill:var(--accent); opacity:.11; }
.sky::after { content:""; position:absolute; inset:auto 0 0 0; height:60px; background:linear-gradient(transparent,var(--bg)); }
.moon { position:absolute; top:58px; right:48px; width:42px; height:42px; border-radius:50%; background:radial-gradient(circle at 35% 35%, #FFFEF8, #F8C471 70%); opacity:.55; box-shadow:0 0 40px 8px rgba(248,196,113,.18); }
:root:not([data-theme="dark"]) .moon { background:radial-gradient(circle at 35% 35%, #fff, #EF82A0 75%); opacity:.35; }
@media (min-width:900px) { .bar .back { display:none; } }
.bar { position:relative; z-index:2; padding:calc(12px + var(--sat)) 16px 0; display:flex; align-items:center; gap:8px; }
.bar .sp { flex:1; }
.round.sm { color:var(--text-2); }
.scroll { flex:1; overflow:auto; position:relative; z-index:1; padding:0 16px calc(60px + var(--sab)); }
.scroll > * { max-width:860px; margin-left:auto; margin-right:auto; }
.hello { padding:10px 6px 4px; }
.hello h1 { font-family:"Noto Serif SC","Songti SC","STSong",serif; font-size:26px; font-weight:700; letter-spacing:1px; line-height:1.25; }
.hello p { color:var(--text-3); margin-top:6px; font-size:14px; }
.dcats { display:flex; gap:8px; overflow-x:auto; padding:12px 0 10px; scrollbar-width:none; }
.dcats button { flex:none; display:inline-flex; align-items:center; gap:6px; padding:7px 14px; border-radius:16px; background:var(--raise); color:var(--text-2); font-size:14px; }
.dcats button small { font-size:11px; color:var(--text-3); }
.dcats button.on { background:var(--accent); color:var(--on-accent); font-weight:600; }
.dcats button.on small { color:var(--on-accent); opacity:.75; }
.dtools { display:flex; gap:8px; align-items:center; padding-bottom:10px; flex-wrap:wrap; }
.dtools .pay { cursor:pointer; line-height:26px; padding:0 10px; font-size:12px; border:1px solid transparent; }
.dtools .pay.off { background:transparent; border-color:var(--line); color:var(--text-3); }
.dtools .pay.off::before { background:var(--text-3); }
.dtools .sp { flex:1; }
.searchrow { display:flex; align-items:center; gap:8px; height:40px; padding:0 14px; border-radius:12px; background:var(--raise); color:var(--text-3); margin-bottom:14px; }
.searchrow input { flex:1; min-width:0; background:none; border:0; outline:none; color:var(--text); }
.shares { display:grid; grid-template-columns:minmax(0,1fr); gap:12px; }
@media (min-width:640px) { .shares { grid-template-columns:repeat(2,minmax(0,1fr)); } }
.share { background:var(--surface); border:1px solid var(--line); border-bottom:4px solid var(--p); border-radius:18px; padding:14px; display:flex; flex-direction:column; gap:10px; min-width:0; }
.share.off { opacity:.6; }
.sh { display:flex; gap:12px; align-items:center; }
.sh .t { flex:1; min-width:0; }
.sh .n { font-weight:600; }
.sh .by { font-size:12px; color:var(--text-3); }
.cat { font-size:11px; color:var(--text-3); border:1px solid var(--line); border-radius:6px; padding:0 6px; white-space:nowrap; }
.share p { font-size:13px; color:var(--text-2); overflow-wrap:anywhere; }
.sf { display:flex; flex-wrap:wrap; align-items:center; gap:8px; font-size:12px; color:var(--text-3); }
.sf .cost { flex:1 1 130px; min-width:0; }
.sf .cost b { color:var(--text); font-weight:600; }
.sub { height:32px; padding:0 14px; border-radius:10px; background:var(--p); color:var(--bg); font-weight:600; font-size:13px; flex:none; margin-left:auto; }
.sub.done { background:var(--pb); color:var(--p); }
.ops { display:flex; gap:10px; align-items:center; flex-wrap:wrap; }
.ops .sp { flex:1; }
.lnk { display:inline-flex; gap:4px; align-items:center; font-size:12px; color:var(--text-3); }
.mini { height:28px; border-radius:8px; background:var(--raise); border:0; color:var(--text-2); font-size:12px; padding:0 6px; max-width:100%; }
.empty p + p { margin-top:4px; font-size:13px; }
</style>
