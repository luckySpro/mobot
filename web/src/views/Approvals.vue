<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { useRoute } from 'vue-router'
import Icon from '../components/Icon.vue'
import { get, post } from '../api'
import { errText, loadPending, relTime, store } from '../store'
import { toast } from '../session'
import { t, tr } from '../i18n'
import { renderMarkdown } from '../md'
import type { Approval } from '../api/types/Approval'

const route = useRoute()
const list = ref<Approval[]>([])
const loaded = ref(false)
const busy = ref<number | null>(null)
const open = ref<number | null>(Number(route.query.id) || null)

const pending = computed(() => list.value.filter((a) => a.status === 'pending'))
const done = computed(() => list.value.filter((a) => a.status !== 'pending').slice(0, 30))

// 只采用最后发出的那次请求：处理前发出的轮询晚到时，不能把处理过的项放回列表。
let seq = 0
async function load() {
  const n = ++seq
  const r = await get<Approval[]>('/approvals')
  if (n !== seq) return
  list.value = r
  loaded.value = true
  if (open.value == null && pending.value.length) open.value = pending.value[0].id
}
let timer: number | undefined
onMounted(() => {
  load().catch(() => toast(tr('加载失败')))
  timer = window.setInterval(() => document.visibilityState === 'visible' && load().catch(() => {}), 20_000)
})
onUnmounted(() => clearInterval(timer))

async function decide(a: Approval, ok: boolean) {
  busy.value = a.id
  seq++
  try {
    await post(`/approvals/${a.id}/${ok ? 'approve' : 'reject'}`)
    toast(a.kind === 'deliver' ? (ok ? tr('已同意，正在送达') : tr('已拒绝，这次结果不会送达')) : ok ? tr('已同意，任务继续运行') : tr('已拒绝，任务会用已有信息作答'))
    await load()
    loadPending()
  } catch (e) {
    toast(errText(e))
    await load().catch(() => {})
  } finally {
    busy.value = null
  }
}

/** 剩余时间，如“还剩 3 小时”。 */
function left(at: string) {
  const ms = new Date(at).getTime() - Date.now()
  if (ms <= 0) return tr('即将超时')
  const h = Math.floor(ms / 3_600_000)
  return h >= 1 ? tr('还剩 {0} 小时', h) : tr('还剩 {0} 分钟', Math.max(1, Math.floor(ms / 60_000)))
}
const statusText: Record<string, () => string> = {
  approved: () => tr('已同意'),
  rejected: () => tr('已拒绝'),
  expired: () => tr('已超时'),
}
</script>

<template>
  <div class="page">
    <div class="chead">
      <RouterLink :to="{ name: 'home' }" class="round sm" :aria-label="t('back')"><Icon name="back" /></RouterLink>
      <div class="t"><div class="n">{{ tr('审批') }}</div><div class="s">{{ store.pending ? tr('{0} 项等你确认', store.pending) : tr('任务需要你确认时会停在这里') }}</div></div>
    </div>
    <div class="pbody"><div class="in">
      <div v-for="a in pending" :key="a.id" class="group card" :class="a.kind">
        <button class="head" :aria-expanded="open === a.id" @click="open = open === a.id ? null : a.id">
          <span class="ic"><Icon :name="a.kind === 'tool' ? 'globe' : 'eye'" :size="18" /></span>
          <span class="l"><b>{{ a.title }}</b><small>{{ relTime(a.created_at) }} · {{ left(a.expires_at) }}</small></span>
          <Icon name="right" :size="18" class="chev" />
        </button>
        <div v-if="open === a.id" class="body">
          <template v-if="a.kind === 'tool'">
            <p class="lead">{{ tr('任务想做这些事，同意后会从停下的地方接着跑；拒绝的话，它会用已有信息作答。') }}</p>
            <ul class="asks"><li v-for="(d, i) in a.detail.split('\n')" :key="i">{{ d }}</li></ul>
          </template>
          <template v-else>
            <p class="lead">{{ tr('这次的结果还没送达。同意后照常送达给你和订阅者；拒绝则不送达，已经花掉的 token 记在你名下。') }}</p>
            <!-- eslint-disable-next-line vue/no-v-html -->
            <div class="md preview" v-html="renderMarkdown(a.preview ?? '')" />
          </template>
          <div class="acts">
            <button class="btn sec" :disabled="busy === a.id" @click="decide(a, false)"><Icon name="close" :size="18" />{{ a.kind === 'tool' ? tr('不允许') : tr('不送达') }}</button>
            <button class="btn pri" :disabled="busy === a.id" @click="decide(a, true)"><Icon name="check" :size="18" />{{ a.kind === 'tool' ? tr('允许，继续') : tr('送达') }}</button>
          </div>
        </div>
      </div>
      <p v-if="loaded && !pending.length" class="empty"><Icon name="check" :size="28" /><br>{{ tr('没有等你确认的事项') }}</p>
      <template v-if="done.length">
        <div class="gtitle">{{ tr('处理过的') }}</div>
        <div class="group">
          <div v-for="a in done" :key="a.id" class="item">
            <span class="dot" :data-s="a.status" />
            <div class="l"><div class="k">{{ a.title }}</div><div class="d">{{ statusText[a.status]?.() ?? a.status }} · {{ relTime(a.decided_at ?? a.created_at) }}</div></div>
            <RouterLink class="round sm" :to="{ name: 'results', query: { task: a.task_id, run: a.run_id } }" :aria-label="tr('查看运行')"><Icon name="right" :size="18" /></RouterLink>
          </div>
        </div>
      </template>
    </div></div>
  </div>
</template>

<style scoped>
.card { border-left:4px solid var(--warn); }
.card.deliver { border-left-color:var(--info); }
.head { display:flex; align-items:center; gap:12px; width:100%; padding:14px; text-align:left; background:none; border:0; color:inherit; font:inherit; cursor:pointer; }
.head .l { flex:1; min-width:0; }
.head b { display:block; font-weight:600; overflow-wrap:anywhere; }
.head small { color:var(--text-3); font-size:13px; }
.chev { color:var(--text-3); transition:transform .15s; flex:none; }
.head[aria-expanded="true"] .chev { transform:rotate(90deg); }
.ic { width:36px; height:36px; border-radius:10px; display:grid; place-items:center; background:var(--warn-bg); color:var(--warn); flex:none; }
.deliver .ic { background:var(--info-bg); color:var(--info); }
.body { padding:0 14px 14px; }
.lead { color:var(--text-2); font-size:14px; margin:0 0 10px; }
.asks { margin:0 0 12px; padding-left:20px; font-family:ui-monospace,Menlo,monospace; font-size:13px; overflow-wrap:anywhere; }
.preview { max-height:320px; overflow:auto; background:var(--raise); border-radius:12px; padding:12px 14px; margin-bottom:12px; min-width:0; overflow-wrap:anywhere; }
.preview :deep(ol), .preview :deep(ul) { padding-left:1.5em; }
.preview :deep(p), .preview :deep(ol), .preview :deep(blockquote) { margin:0 0 6px; }
.acts { display:flex; gap:8px; justify-content:flex-end; flex-wrap:wrap; }
.dot { width:8px; height:8px; border-radius:50%; background:var(--accent); flex:none; }
.dot[data-s="rejected"] { background:var(--danger); }
.dot[data-s="expired"] { background:var(--text-3); }
.empty :deep(svg) { color:var(--accent); }
</style>
