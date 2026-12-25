<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import Icon from './Icon.vue'
import Mascot from './Mascot.vue'
import { del, get, post, put } from '../api'
import { errText, relTime, schedText, statusText, store, sysText } from '../store'
import { toast } from '../session'
import { t, tr } from '../i18n'
import type { Assistant } from '../api/types/Assistant'
import type { Memory } from '../api/types/Memory'
import type { Run } from '../api/types/Run'
import type { Task } from '../api/types/Task'

const p = defineProps<{ a: Assistant }>()
const route = useRoute()
const router = useRouter()
const tasks = ref<Task[]>([])
const runs = ref<Run[]>([])
const topics = computed(() => store.convs.filter((c) => c.assistant_id === p.a.id && c.kind === 'chat' && c.id !== p.a.conversation_id))
const more = ref(false)
const memories = ref<Memory[]>([])
/** 正在编辑的记忆：0 是新增。 */
const editing = ref<number | null>(null)
const draft = ref('')
const hasDigest = ref(true)

function editMemory(m?: Memory) {
  editing.value = m?.id ?? 0
  draft.value = m?.content ?? ''
}
async function saveMemory() {
  const content = draft.value.trim()
  if (!content) return
  try {
    if (editing.value) await put(`/memories/${editing.value}`, { content })
    else await post(`/assistants/${p.a.id}/memories`, { content })
    editing.value = null
    await load()
  } catch (e) {
    toast(errText(e))
  }
}
async function forget(m: Memory) {
  try {
    await del(`/memories/${m.id}`)
    editing.value = null
    await load()
  } catch (e) {
    toast(errText(e))
  }
}
async function enableDigest() {
  try {
    await post<Task>('/me/digest', { timezone: Intl.DateTimeFormat().resolvedOptions().timeZone || null })
    toast(tr('已开启，每天早上 8 点发到小墨的对话'))
    await load()
  } catch (e) {
    toast(errText(e))
  }
}

async function load() {
  const id = p.a.id
  const [ts, rs, ms] = await Promise.all([
    get<Task[]>('/tasks').catch(() => null),
    get<Run[]>(`/runs?assistant_id=${id}&limit=5`).catch(() => null),
    get<Memory[]>(`/assistants/${id}/memories`).catch(() => null),
  ])
  if (id !== p.a.id) return
  if (ts) {
    tasks.value = ts.filter((x) => x.assistant_id === id)
    hasDigest.value = ts.some((x) => x.kind === 'digest')
  }
  if (ms) memories.value = ms
  if (rs) runs.value = rs
}
onMounted(load)
// 运行开始或结束时刷新任务和结果。
watch(() => [p.a.id, p.a.state, p.a.updated_at, store.infoTick], load)

async function toggle(x: Task) {
  try {
    const n = await put<Task>(`/tasks/${x.id}`, {
      title: x.title, prompt: x.prompt, skill_id: x.skill_id, schedule: x.schedule, timezone: x.timezone,
      enabled: !x.enabled, use_web: x.use_web, notify_url: null,
    })
    Object.assign(x, n)
    toast(n.enabled ? tr('已启用') : tr('已暂停'))
  } catch (e) {
    toast(errText(e))
  }
}
const edit = () => router.push({ path: route.path, query: { form: p.a.id } })
</script>

<template>
  <div class="info">
    <div class="prof">
      <Mascot :name="a.avatar" :size="84" />
      <h2>{{ sysText(a.name) }}</h2>
      <p>{{ a.duty || (a.is_primary ? tr('通用助手，什么都可以交给它') : tr('还没写它负责什么')) }}</p>
      <button class="btn sec" @click="edit"><Icon name="edit" :size="16" />{{ tr('修改') }}</button>
    </div>
    <div class="lb">{{ t('tasks') }}<RouterLink :to="{ name: 'task', params: { id: 'new' }, query: { assistant: a.id } }">{{ tr('添加') }}</RouterLink></div>
    <div class="group">
      <div v-for="x in tasks" :key="x.id" class="line">
        <RouterLink :to="{ name: 'task', params: { id: x.id } }" class="g">{{ x.title }}
          <small>{{ schedText(x.schedule_text) }}<template v-if="!x.enabled"> · {{ tr('已暂停') }}</template><template v-else-if="x.last_status"> · {{ tr('上次{0}', statusText[x.last_status] ?? x.last_status) }}</template></small>
        </RouterLink>
        <button class="sw" role="switch" :aria-checked="x.enabled" :aria-label="x.title" @click="toggle(x)" />
      </div>
      <div v-if="a.is_primary && !hasDigest" class="line">
        <span class="g">{{ tr('每日摘要') }}<small>{{ tr('每天早上汇总各助手的进展和等你处理的事，会用一点额度') }}</small></span>
        <button class="btn sec" @click="enableDigest">{{ tr('开启') }}</button>
      </div>
      <p v-else-if="!tasks.length" class="line none">{{ tr('还没有定时任务') }}</p>
    </div>
    <div class="lb">{{ tr('记住的事') }}<button v-if="editing !== 0" @click="editMemory()">{{ tr('添加') }}</button></div>
    <div class="group">
      <template v-for="m in memories" :key="m.id">
        <form v-if="editing === m.id" class="line mem" @submit.prevent="saveMemory">
          <textarea v-model="draft" class="field" rows="2" maxlength="300" :aria-label="tr('记住的事')" />
          <span class="ma"><button type="button" class="btn danger" @click="forget(m)">{{ t('delete') }}</button><i /><button type="button" class="btn sec" @click="editing = null">{{ t('cancel') }}</button><button class="btn pri">{{ t('save') }}</button></span>
        </form>
        <button v-else class="line" @click="editMemory(m)"><span class="g">{{ m.content }}</span><Icon name="edit" :size="16" /></button>
      </template>
      <form v-if="editing === 0" class="line mem" @submit.prevent="saveMemory">
        <textarea v-model="draft" class="field" rows="2" maxlength="300" :placeholder="tr('如 汇报先说结论，再说细节')" :aria-label="tr('记住的事')" />
        <span class="ma"><i /><button type="button" class="btn sec" @click="editing = null">{{ t('cancel') }}</button><button class="btn pri">{{ t('save') }}</button></span>
      </form>
      <p v-else-if="!memories.length" class="line none">{{ tr('还没有。在对话里让它记住，或点“添加”') }}</p>
    </div>
    <template v-if="runs.length">
      <div class="lb">{{ tr('最近结果') }}<RouterLink :to="{ name: 'results', query: { assistant: a.id } }">{{ tr('全部') }}</RouterLink></div>
      <div class="group">
        <RouterLink v-for="r in runs" :key="r.id" :to="{ name: 'results', query: { task: r.task_id, run: r.id } }" class="line">
          <span class="g">{{ r.task_title }}<small>{{ relTime(r.started_at) }} · {{ statusText[r.status] ?? r.status }}</small></span><Icon name="right" :size="18" />
        </RouterLink>
      </div>
    </template>
    <template v-if="topics.length">
      <div class="lb">{{ tr('以前的话题') }}</div>
      <div class="group">
        <RouterLink v-for="c in more ? topics : topics.slice(0, 5)" :key="c.id" :to="{ name: 'chat', params: { id: c.id } }" class="line">
          <span class="g"><span class="el">{{ sysText(c.title) }}</span><small>{{ relTime(c.updated_at) }}</small></span><Icon name="right" :size="18" />
        </RouterLink>
        <button v-if="!more && topics.length > 5" class="line all" @click="more = true">{{ tr('显示全部 {0} 个', topics.length) }}</button>
      </div>
    </template>
  </div>
</template>

<style scoped>
.info { padding:0 16px calc(28px + var(--sab)); }
.prof { display:flex; flex-direction:column; align-items:center; text-align:center; gap:8px; padding:24px 0 6px; }
h2 { font-size:20px; }
.prof p { font-size:14px; color:var(--text-3); overflow-wrap:anywhere; white-space:pre-line; display:-webkit-box; -webkit-line-clamp:6; -webkit-box-orient:vertical; overflow:hidden; }
.lb { display:flex; justify-content:space-between; font-size:13px; color:var(--text-3); margin:18px 4px 8px; }
.lb a, .lb button { color:var(--accent); font-size:13px; font-weight:600; text-decoration:none; }
.group { margin-bottom:0; }
.line { display:flex; align-items:center; gap:12px; width:100%; min-height:52px; padding:10px 14px; color:inherit; text-decoration:none; text-align:left; border-top:1px solid var(--line); }
.line:first-child { border-top:0; }
.line svg { color:var(--text-3); }
.g { flex:1; min-width:0; color:inherit; text-decoration:none; overflow-wrap:anywhere; }
.el { display:block; white-space:nowrap; overflow:hidden; text-overflow:ellipsis; }
small { display:block; font-size:13px; color:var(--text-3); }
.mem { flex-direction:column; align-items:stretch; gap:8px; }
.mem textarea { min-height:64px; }
.ma { display:flex; flex-wrap:wrap; gap:8px; }
.ma i { flex:1; }
.none { color:var(--text-3); font-size:14px; }
.all { color:var(--accent); font-size:14px; font-weight:600; }
.sw { width:42px; height:26px; border-radius:13px; background:var(--line); position:relative; flex:none; transition:background .15s; }
.sw::before { content:""; position:absolute; inset:-9px; }
.sw::after { content:""; position:absolute; left:3px; top:3px; width:20px; height:20px; border-radius:50%; background:var(--surface); transition:transform .15s; }
.sw[aria-checked=true] { background:var(--accent); }
.sw[aria-checked=true]::after { transform:translateX(16px); background:var(--on-accent); }
</style>
