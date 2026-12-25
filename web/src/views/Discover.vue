<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import Icon from '../components/Icon.vue'
import Mascot from '../components/Mascot.vue'
import PostCard from '../components/PostCard.vue'
import ShareCard from '../components/ShareCard.vue'
import { del, get, post } from '../api'
import { errText, sysText } from '../store'
import { toast } from '../session'
import { mascotOf, perHead } from '../share'
import { tr } from '../i18n'
import type { DiscoverPage } from '../api/types/DiscoverPage'
import type { Post } from '../api/types/Post'

type Tab = 'all' | 'subs' | 'posts' | 'mine'
const route = useRoute()
const router = useRouter()
const page = ref<DiscoverPage | null>(null)
const failed = ref(false)
const q = ref(String(route.query.q ?? ''))
/** 筛选都放在地址里：看完详情返回时还在原来的位置，也能把筛好的页面发给别人。 */
const tab = computed<Tab>(() => (['subs', 'posts', 'mine'].includes(String(route.query.tab)) ? (route.query.tab as Tab) : 'all'))
const cat = computed(() => String(route.query.cat ?? ''))
const by = computed(() => Number(route.query.by) || 0)
const fee = computed(() => String(route.query.fee ?? ''))
const sort = computed(() => String(route.query.sort ?? 'hot'))
const tabs: { id: Tab; label: string }[] = [
  { id: 'all', label: tr('推荐') },
  { id: 'subs', label: tr('订阅') },
  { id: 'posts', label: tr('作品') },
  { id: 'mine', label: tr('我的') },
]
function go(x: Record<string, string>) {
  const query = Object.fromEntries(Object.entries({ ...route.query, ...x }).filter(([, v]) => v))
  router.replace({ query })
}

let seq = 0
async function load(text = String(route.query.q ?? '')) {
  const n = ++seq
  try {
    const d = await get<DiscoverPage>(`/discover?q=${encodeURIComponent(text)}`)
    if (n !== seq) return
    page.value = d
    failed.value = false
  } catch (e) {
    if (n !== seq) return
    failed.value = true
    toast(errText(e, tr('加载失败')))
  }
}
onMounted(() => load())
let timer: number | undefined
/** 输入框最近写进地址的词；地址变成别的词，说明是前进后退或点了链接。 */
let sent = q.value.trim()
function search(wait = 0) {
  clearTimeout(timer)
  timer = window.setTimeout(() => {
    timer = undefined
    sent = q.value.trim()
    // 上次没取到时，同一个词也重新取。
    if (failed.value && sent === String(route.query.q ?? '')) load(sent)
    else go({ q: sent })
  }, wait)
}
/** 以地址为准取结果：打字、清除、浏览器前进后退都走这里；前进后退时丢掉还没提交的输入。 */
watch(() => String(route.query.q ?? ''), (v) => {
  if (route.name !== 'discover') return
  if (v !== sent) {
    clearTimeout(timer)
    timer = undefined
    q.value = sent = v
  }
  load(v)
})
onUnmounted(() => clearTimeout(timer))

const searching = computed(() => !!String(route.query.q ?? ''))
const inScope = (x: { category: string; owner_id: number }) => (!cat.value || x.category === cat.value) && (!by.value || x.owner_id === by.value)
const subs = computed(() => {
  const xs = (page.value?.items ?? []).filter((s) => inScope(s) && (!fee.value || (perHead(s) === 0 && !(s.mine && s.pay_mode === 'paid'))))
  const cost = (n: number | null) => n ?? Number.MAX_SAFE_INTEGER
  if (sort.value === 'new') return [...xs].sort((a, b) => b.id - a.id)
  if (sort.value === 'cheap') return [...xs].sort((a, b) => cost(perHead(a)) - cost(perHead(b)))
  return [...xs].sort((a, b) => b.subscribers - a.subscribers || b.id - a.id)
})
const posts = computed(() => {
  const xs = (page.value?.posts ?? []).filter(inScope)
  return sort.value === 'new' ? [...xs].sort((a, b) => b.id - a.id) : [...xs].sort((a, b) => b.saves - a.saves || b.id - a.id)
})
const fresh = computed(() => [...posts.value].sort((a, b) => b.id - a.id))
const author = computed(() => [...(page.value?.items ?? []), ...(page.value?.posts ?? [])].find((x) => x.owner_id === by.value)?.owner)
const counts = computed(() => {
  const m: Record<string, number> = {}
  const d = page.value
  if (tab.value !== 'posts') for (const s of d?.items ?? []) m[s.category] = (m[s.category] ?? 0) + 1
  if (tab.value !== 'subs') for (const s of d?.posts ?? []) m[s.category] = (m[s.category] ?? 0) + 1
  return m
})
const mine = computed(() => {
  const d = page.value
  return [
    { t: tr('我订阅的'), subs: d?.items.filter((s) => s.subscribed) ?? [], posts: [] as Post[], none: tr('还没有订阅。订阅后，每次更新会自动发给你。') },
    { t: tr('我收藏的'), subs: [], posts: d?.posts.filter((p) => p.saved) ?? [], none: tr('看到有用的作品，点书签就会留在这里。') },
    { t: tr('我分享的'), subs: d?.items.filter((s) => s.mine) ?? [], posts: d?.posts.filter((p) => p.mine) ?? [], none: tr('在“结果”或对话里点“分享”，就能把内容发布到这里。') },
  ]
})
const narrowed = computed(() => !!(searching.value || cat.value || by.value || fee.value))
function clear() {
  clearTimeout(timer)
  timer = undefined
  q.value = ''
  router.replace({ query: tab.value === 'all' ? {} : { tab: tab.value } })
}

async function save(p: Post) {
  try {
    if (p.saved) await del(`/posts/${p.id}/save`)
    else await post(`/posts/${p.id}/save`)
    p.saves += p.saved ? -1 : 1
    p.saved = !p.saved
  } catch (e) {
    toast(errText(e))
  }
}
</script>

<template>
  <div class="page">
    <div class="scroll">
      <div class="top">
        <h1>{{ tr('发现') }}</h1>
        <RouterLink :to="{ name: 'results' }" class="btn sec"><Icon name="share" :size="16" />{{ tr('分享我的结果') }}</RouterLink>
      </div>
      <div class="stick">
        <label class="find"><Icon name="search" :size="20" /><input v-model="q" type="search" @input="search(250)" enterkeyhint="search" :placeholder="tr('想找什么？试试 新闻、汇率、论文')" :aria-label="tr('搜索发现')">
          <button v-if="q" type="button" :aria-label="tr('清空')" @click="q = ''; search()"><Icon name="close" :size="16" /></button></label>
        <nav class="tabs">
          <button v-for="x in tabs" :key="x.id" :class="{ on: tab === x.id }" :aria-pressed="tab === x.id" @click="go({ tab: x.id === 'all' ? '' : x.id })">{{ x.label }}</button>
        </nav>
      </div>

      <p v-if="failed" class="empty">{{ tr('加载失败') }} <button class="lnk" @click="load()">{{ tr('重试') }}</button></p>
      <p v-else-if="!page" class="empty">{{ tr('加载中…') }}</p>
      <template v-else-if="tab === 'mine'">
        <section v-for="g in mine" :key="g.t">
          <div class="sh"><h2>{{ g.t }}</h2></div>
          <div v-if="g.subs.length + g.posts.length" class="cards">
            <ShareCard v-for="s in g.subs" :key="`s${s.id}`" :s="s" :cats="page.categories" />
            <PostCard v-for="p in g.posts" :key="`p${p.id}`" :p="p" @save="save(p)" />
          </div>
          <p v-else class="muted none">{{ searching ? tr('没有找到') : g.none }}</p>
        </section>
      </template>
      <template v-else>
        <div class="chips">
          <button :class="{ on: !cat }" @click="go({ cat: '' })">{{ tr('全部') }}</button>
          <button v-for="c in page.categories" :key="c" :class="{ on: cat === c }" @click="go({ cat: cat === c ? '' : c })">
            <Mascot :name="mascotOf(c, page.categories)" :size="20" />{{ sysText(c) }}<small v-if="counts[c]">{{ counts[c] }}</small></button>
        </div>
        <div v-if="by || tab !== 'all'" class="tools">
          <button v-if="by" class="chip" @click="go({ by: '' })">{{ tr('作者：{0}', author ?? '') }}<Icon name="close" :size="14" /></button>
          <button v-if="tab === 'subs'" class="chip" :class="{ on: fee }" :aria-pressed="!!fee" @click="go({ fee: fee ? '' : 'free' })">{{ tr('只看免费') }}</button>
          <span class="sp" />
          <select v-if="tab !== 'all'" class="field sort" :value="sort" :aria-label="tr('排序')" @change="go({ sort: ($event.target as HTMLSelectElement).value })">
            <option value="hot">{{ tab === 'subs' ? tr('最多订阅') : tr('最多收藏') }}</option>
            <option value="new">{{ tr('最新') }}</option>
            <option v-if="tab === 'subs'" value="cheap">{{ tr('最省 token') }}</option>
          </select>
        </div>

        <section v-if="tab !== 'posts' && subs.length">
          <div v-if="tab === 'all'" class="sh"><h2>{{ narrowed ? tr('订阅') : tr('大家在订') }}</h2><button v-if="subs.length > 4" class="lnk" @click="go({ tab: 'subs' })">{{ tr('全部 {0} 个', subs.length) }}<Icon name="right" :size="14" /></button></div>
          <div class="cards"><ShareCard v-for="s in tab === 'all' ? subs.slice(0, 4) : subs" :key="s.id" :s="s" :cats="page.categories" /></div>
        </section>
        <section v-if="tab !== 'subs' && posts.length">
          <div v-if="tab === 'all'" class="sh"><h2>{{ narrowed ? tr('作品') : tr('最新作品') }}</h2><button v-if="posts.length > 6" class="lnk" @click="go({ tab: 'posts' })">{{ tr('全部 {0} 个', posts.length) }}<Icon name="right" :size="14" /></button></div>
          <div class="cards"><PostCard v-for="p in tab === 'all' ? fresh.slice(0, 6) : posts" :key="p.id" :p="p" @save="save(p)" /></div>
        </section>
        <div v-if="!(tab !== 'posts' && subs.length) && !(tab !== 'subs' && posts.length)" class="empty">
          <template v-if="narrowed">
            <p>{{ tr('没有符合条件的内容') }}</p>
            <button class="btn sec" @click="clear">{{ tr('清除筛选') }}</button>
          </template>
          <template v-else>
            <p>{{ tr('还没有人分享。') }}</p>
            <p class="muted">{{ tr('在“结果”或对话里点“分享”，就能把内容发布到这里。') }}</p>
          </template>
        </div>
      </template>
    </div>
  </div>
</template>

<style scoped>
.scroll { flex:1; overflow:auto; padding:0 16px calc(90px + var(--sab)); }
.scroll > * { max-width:920px; margin-left:auto; margin-right:auto; }
.top { display:flex; align-items:center; justify-content:space-between; gap:12px; padding:calc(16px + var(--sat)) 0 10px; }
h1 { font-size:24px; font-weight:700; }
.stick { position:sticky; top:0; z-index:3; background:var(--bg); padding:6px 0 8px; }
.find { display:flex; align-items:center; gap:10px; height:48px; padding:0 6px 0 16px; border-radius:16px; background:var(--surface); border:1px solid var(--line); color:var(--text-3); }
.find:focus-within { border-color:var(--accent); }
.find input { flex:1; min-width:0; height:100%; background:none; border:0; outline:none; color:var(--text); font-size:15px; }
.find input::-webkit-search-cancel-button { display:none; }
.find button { width:36px; height:36px; display:grid; place-items:center; color:var(--text-3); }
.tabs { display:flex; gap:20px; margin-top:8px; border-bottom:1px solid var(--line); }
.tabs button { padding:9px 2px; font-size:15px; color:var(--text-2); border-bottom:2px solid transparent; margin-bottom:-1px; }
.tabs button.on { color:var(--text); font-weight:600; border-color:var(--accent); }
.chips { display:flex; gap:8px; overflow-x:auto; padding:10px 0 4px; scrollbar-width:none; }
.chips button, .chip { flex:none; display:inline-flex; align-items:center; gap:6px; height:36px; padding:0 13px; border-radius:18px; background:var(--raise); color:var(--text-2); font-size:14px; }
.chips small { font-size:11px; color:var(--text-3); }
.chips .on, .chip.on { background:var(--accent); color:var(--on-accent); font-weight:600; }
.chips .on small { color:inherit; opacity:.75; }
.tools { display:flex; gap:8px; align-items:center; padding-top:8px; }
.sp { flex:1; }
.sort { width:auto; height:36px; font-size:13px; }
section { margin-top:14px; }
.sh { display:flex; align-items:center; justify-content:space-between; margin:6px 2px 10px; }
h2 { font-size:16px; font-weight:600; }
.lnk { display:inline-flex; align-items:center; gap:2px; font-size:13px; color:var(--accent); }
.cards { display:grid; grid-template-columns:minmax(0,1fr); gap:10px; }
@media (min-width:640px) { .cards { grid-template-columns:repeat(2,minmax(0,1fr)); } }
.none { font-size:13px; padding:4px 2px 10px; }
.empty .btn { margin-top:12px; }
</style>
