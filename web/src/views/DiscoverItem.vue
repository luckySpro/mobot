<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import Icon from '../components/Icon.vue'
import PublishForm from '../components/PublishForm.vue'
import { del, get, HttpError, post, put } from '../api'
import { errText, fmtTokens, loadConvs, relTime, schedText, store, sysText } from '../store'
import { session, toast } from '../session'
import { useConfirm } from '../confirm'
import { renderMarkdown } from '../md'
import { costText } from '../share'
import { payLabel, tr } from '../i18n'
import type { Conversation } from '../api/types/Conversation'
import type { Post } from '../api/types/Post'
import type { Share } from '../api/types/Share'
import type { Task } from '../api/types/Task'

/** 发现里的详情：先看样例或全文，再决定订阅、收藏。 */
const route = useRoute()
const router = useRouter()
const id = Number(route.params.id)
const isPost = route.name === 'post'
const s = ref<Share | null>(null)
const p = ref<Post | null>(null)
const it = computed(() => s.value ?? p.value)
const gone = ref(false)
const busy = ref(false)
const editing = ref(false)
const isAdmin = computed(() => session.user?.role === 'admin')
const { armed, confirmed } = useConfirm()

async function load() {
  try {
    if (isPost) p.value = await get<Post>(`/posts/${id}`)
    else s.value = await get<Share>(`/shares/${id}`)
  } catch (e) {
    if (e instanceof HttpError && e.status === 404) gone.value = true
    else toast(errText(e, tr('加载失败')))
  }
}
onMounted(load)
/** 从列表进来就返回列表原来的位置，直接打开链接时回到发现首页。 */
function back() {
  if (window.history.state?.back) router.back()
  else router.replace({ name: 'discover' })
}
async function act(f: () => Promise<unknown>, fail = tr('操作失败')) {
  busy.value = true
  try {
    await f()
  } catch (e) {
    toast(errText(e, fail))
    // 价格可能刚变过，重新取一次让人看到现在的条件。
    if (e instanceof HttpError && e.status === 409) await load()
  } finally {
    busy.value = false
  }
}
const subscribe = () => act(async () => {
  const c = await post<Conversation>(`/shares/${id}/subscribe`, { price: s.value!.price, schedule_text: s.value!.schedule_text })
  await loadConvs().catch(() => {})
  toast(tr('已订阅“{0}”', s.value!.title))
  router.push({ name: 'chat', params: { id: c.id } })
}, tr('订阅失败'))
const accept = () => act(async () => {
  s.value = await post<Share>(`/shares/${id}/accept`, { price: s.value!.price, schedule_text: s.value!.schedule_text })
  toast(tr('已确认，下次更新会照常发给你'))
})
const openSub = () => act(async () => {
  if (!store.convsLoaded) await loadConvs()
  const c = store.convs.find((x) => x.share_id === id)
  if (c) router.push({ name: 'chat', params: { id: c.id } })
})
const copyTask = () => act(async () => {
  const x = await post<Task>(`/shares/${id}/copy`)
  loadConvs().catch(() => {})
  toast(tr('已复制成新助手，任务默认暂停，改好后记得启用'))
  router.push({ name: 'assistant', params: { id: x.assistant_id } })
}, tr('复制失败'))
const adminShare = (pay: string | null, enabled: boolean) => act(async () => {
  await put(`/admin/shares/${id}`, { pay_mode: pay, enabled, category: null })
  await load()
  toast(tr('已更新'))
}, tr('更新失败'))
const adminPost = () => act(async () => {
  p.value = await put<Post>(`/admin/posts/${id}`, { enabled: !p.value!.enabled })
  toast(tr('已更新'))
}, tr('更新失败'))
const save = () => act(async () => {
  if (p.value!.saved) await del(`/posts/${id}/save`)
  else await post(`/posts/${id}/save`)
  await load()
})
function remove() {
  if (!confirmed(id)) return
  act(async () => {
    await del(`/posts/${id}`)
    toast(tr('已撤下'))
    router.replace({ name: 'discover', query: { tab: 'mine' } })
  })
}
async function copyText() {
  try {
    await navigator.clipboard.writeText(p.value!.content)
    toast(tr('已复制'))
  } catch {
    toast(tr('复制失败'))
  }
}
function edited() {
  editing.value = false
  load()
}
</script>

<template>
  <div class="page">
    <div class="chead">
      <button class="round sm" :aria-label="tr('返回')" @click="back"><Icon name="back" /></button>
      <div class="t"><div class="n">{{ isPost ? tr('作品') : tr('订阅') }}</div></div>
      <button v-if="p" class="round sm sv" :class="{ on: p.saved }" :aria-pressed="p.saved" :aria-label="p.saved ? tr('取消收藏') : tr('收藏')" :disabled="busy" @click="save"><Icon name="bookmark" :size="20" /></button>
    </div>
    <div class="pbody"><div class="in">
      <p v-if="gone" class="empty">{{ tr('这个内容已经撤下。') }}</p>
      <p v-else-if="!it" class="empty">{{ tr('加载中…') }}</p>
      <template v-else>
        <h1>{{ it.title }}</h1>
        <p class="by"><RouterLink :to="{ name: 'discover', query: { by: it.owner_id } }">{{ it.owner }}</RouterLink> · <RouterLink :to="{ name: 'discover', query: { cat: it.category } }">{{ sysText(it.category) }}</RouterLink> · {{ relTime(it.created_at) }}<template v-if="p?.saves"> · {{ tr('{0} 人收藏', p.saves) }}</template><template v-if="!it.enabled"> · {{ tr('已下架') }}</template></p>
        <p v-if="it.description" class="desc">{{ it.description }}</p>

        <template v-if="s">
          <dl class="facts">
            <div><dt>{{ tr('更新频率') }}</dt><dd>{{ schedText(s.schedule_text) }}</dd></div>
            <div><dt>{{ tr('你要付') }}</dt><dd>{{ s.mine ? '—' : costText(s) }}</dd></div>
            <div><dt>{{ tr('订阅人数') }}</dt><dd>{{ s.subscribers }}</dd></div>
            <div><dt>{{ tr('上次更新') }}</dt><dd>{{ s.last_run_at ? relTime(s.last_run_at) : '—' }}</dd></div>
          </dl>
          <div v-if="s.needs_accept" class="warnbox">{{ tr('价格或更新频率变了：现在 {0}，每次 {1} token。确认之前不会收到更新，也不会扣费。', schedText(s.schedule_text), fmtTokens(s.price)) }}</div>
          <div class="cta">
            <RouterLink v-if="s.mine" :to="{ name: 'task', params: { id: s.task_id } }" class="btn pri">{{ tr('管理分享') }}</RouterLink>
            <button v-else-if="s.needs_accept" class="btn pri" :disabled="busy" @click="accept">{{ tr('确认新条件') }}</button>
            <button v-else-if="s.subscribed" class="btn pri" :disabled="busy" @click="openSub">{{ tr('打开订阅') }}</button>
            <button v-else class="btn pri" :disabled="busy || !s.enabled" @click="subscribe">{{ s.pay_mode === 'paid' ? tr('订阅，每次 {0} token', fmtTokens(s.price)) : tr('订阅') }}</button>
            <button v-if="s.allow_copy && !s.mine" class="btn sec" :disabled="busy" @click="copyTask"><Icon name="copy" :size="16" />{{ tr('复制成我的助手') }}</button>
          </div>
          <p v-if="s.pay_mode === 'paid' && !s.mine" class="hintline">{{ tr('只在自动更新成功后扣，手动运行和失败都不扣；余额不够时跳过，不会扣成负数。') }}</p>
          <div class="gtitle st">{{ tr('最近一次更新') }}</div>
          <div class="group sample">
            <template v-if="s.sample"><div class="md" v-html="renderMarkdown(s.sample)" /><p v-if="s.pay_mode === 'paid' && !s.mine" class="hintline">{{ tr('这里只显示开头，订阅后收到全文。') }}</p></template>
            <p v-else class="muted">{{ tr('分享后还没有更新过，下次运行后这里会有样例。') }}</p>
          </div>
        </template>

        <template v-if="p">
          <div class="group sample"><div class="md" v-html="renderMarkdown(p.content)" /></div>
          <RouterLink v-if="p.share_id" :to="{ name: 'share', params: { id: p.share_id } }" class="more"><Icon name="clock" :size="20" /><div><b>{{ tr('想持续收到这样的内容？') }}</b><span>{{ tr('它来自一个开放订阅的任务，订阅后每次更新都会发给你。') }}</span></div><Icon name="right" :size="18" /></RouterLink>
          <div class="cta">
            <button class="btn sec" @click="copyText"><Icon name="copy" :size="16" />{{ tr('复制正文') }}</button>
            <template v-if="p.mine">
              <button class="btn sec" @click="editing = true"><Icon name="edit" :size="16" />{{ tr('修改') }}</button>
              <button class="btn danger" :disabled="busy" @click="remove">{{ armed === id ? tr('再点一次确认撤下') : tr('撤下') }}</button>
            </template>
          </div>
        </template>

        <template v-if="isAdmin">
          <div class="gtitle st">{{ tr('管理员') }}</div>
          <div class="group adm">
            <select v-if="s" class="field" :value="s.pay_mode_override ? s.pay_mode : ''" :aria-label="tr('出钱方式')" @change="adminShare(($event.target as HTMLSelectElement).value || null, s.enabled)">
              <option value="">{{ tr('跟随默认') }}</option>
              <option v-for="m in ['split', 'owner', 'platform']" :key="m" :value="m">{{ payLabel(m) }}</option>
            </select>
            <button class="btn sec" :disabled="busy" @click="s ? adminShare(s.pay_mode_override ? s.pay_mode : null, !s.enabled) : adminPost()">{{ it.enabled ? tr('下架') : tr('上架') }}</button>
          </div>
        </template>
      </template>
    </div></div>
    <PublishForm v-if="editing && p" :editing="p" @close="editing = false" @done="edited" />
  </div>
</template>

<style scoped>
.round.sm { color:var(--text-2); }
.sv.on { color:var(--accent); }
.sv.on :deep(svg) { fill:currentColor; }
h1 { font-size:22px; font-weight:700; line-height:1.3; overflow-wrap:anywhere; }
.by { font-size:13px; color:var(--text-3); margin-top:6px; }
.by a { color:var(--text-2); }
.desc { margin-top:10px; color:var(--text-2); overflow-wrap:anywhere; }
.facts { display:grid; grid-template-columns:repeat(2,minmax(0,1fr)); gap:1px; background:var(--line); border:1px solid var(--line); border-radius:16px; overflow:hidden; margin:16px 0; }
@media (min-width:640px) { .facts { grid-template-columns:repeat(4,minmax(0,1fr)); } }
.facts div { background:var(--surface); padding:12px 14px; }
dt { font-size:12px; color:var(--text-3); }
dd { margin:2px 0 0; font-weight:600; font-size:14px; overflow-wrap:anywhere; }
.cta { display:flex; flex-wrap:wrap; gap:8px; margin:14px 0 8px; }
.st { margin-top:20px; }
.sample { padding:14px 16px; margin-top:14px; overflow-wrap:anywhere; }
.st + .sample { margin-top:0; }
.md :deep(p) { margin:0 0 8px; }
.md :deep(p.h) { font-weight:700; margin-top:6px; }
.md :deep(ul), .md :deep(ol) { padding-left:20px; margin:0 0 8px; }
.md :deep(pre) { background:var(--raise); padding:10px; border-radius:10px; overflow-x:auto; }
.more { display:flex; gap:12px; align-items:center; padding:14px; border-radius:16px; background:var(--accent-soft); color:var(--accent); text-decoration:none; }
.more div { flex:1; min-width:0; display:flex; flex-direction:column; }
.more span { font-size:13px; color:var(--text-2); }
.adm { display:flex; gap:8px; padding:12px; }
.adm .btn { flex:none; }
</style>
