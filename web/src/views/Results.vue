<script setup lang="ts">
import { computed, nextTick, onMounted, ref, watch } from 'vue'
import { useRoute } from 'vue-router'
import SegNav from '../components/SegNav.vue'
import Icon from '../components/Icon.vue'
import Mascot from '../components/Mascot.vue'
import PublishForm from '../components/PublishForm.vue'
import { get, post } from '../api'
import { errText, fmtTokens, relTime, statusText, store, sysText, triggerText } from '../store'
import { toast } from '../session'
import { renderMarkdown } from '../md'
import { diffLines } from '../diff'
import { payLabel, t, tr } from '../i18n'
import type { Run } from '../api/types/Run'
import type { Task } from '../api/types/Task'
import type { ModelOption } from '../api/types/ModelOption'

const route = useRoute()
const runs = ref<Run[] | null>(null)
const tasks = ref<Task[]>([])
const models = ref<ModelOption[]>([])
const filter = ref<string>(route.query.task ? String(route.query.task) : '')
const runId = Number(route.query.run) || null
const assistantId = Number(route.query.assistant) || null
const open = ref<Set<number>>(new Set(runId ? [runId] : []))
const rerunFor = ref<number | null>(null)
const rerunModel = ref('')
const reviseFor = ref<number | null>(null)
const reviseText = ref('')
const reviseModel = ref('')
const busy = ref(false)
const shareFor = ref<number | null>(null)
const pick = ref<number[]>([])

async function load() {
  const q = filter.value ? `?task_id=${filter.value}&limit=200` : assistantId ? `?assistant_id=${assistantId}&limit=200` : '?limit=200'
  runs.value = await get<Run[]>(`/runs${q}`)
}
const reload = () => load().catch(() => toast(tr('加载失败')))
watch(filter, reload)
onMounted(async () => {
  tasks.value = await get<Task[]>('/tasks').catch(() => [])
  models.value = await get<ModelOption[]>('/models').catch(() => [])
  await load().catch(() => toast(tr('加载失败')))
  if (runId) nextTick(() => document.getElementById(`run-${runId}`)?.scrollIntoView({ block: 'start' }))
})
/** 结果来自哪个助手；助手列表还没加载时先不显示形象。 */
const faceOf = (r: Run) => store.assistants.find((a) => a.id === r.assistant_id)
const shown = computed(() => runs.value ?? [])

function toggle(id: number) {
  const s = new Set(open.value)
  if (s.has(id)) s.delete(id)
  else s.add(id)
  open.value = s
}
async function copy(r: Run) {
  try {
    await navigator.clipboard.writeText(r.content)
    toast(tr('已复制'))
  } catch {
    toast(tr('复制失败'))
  }
}
async function rerun(r: Run) {
  try {
    await post(`/tasks/${r.task_id}/run`, { model_id: rerunModel.value ? Number(rerunModel.value) : null })
    rerunFor.value = null
    toast(tr('已开始重跑，完成后出现在列表顶部'))
    setTimeout(reload, 2000)
    setTimeout(reload, 8000)
  } catch (e) {
    toast(errText(e, tr('重跑失败')))
  }
}
async function revise(r: Run) {
  if (!reviseText.value.trim()) return toast(tr('写一下要怎么改'))
  busy.value = true
  try {
    await post(`/runs/${r.id}/revise`, {
      instruction: reviseText.value,
      model_id: reviseModel.value ? Number(reviseModel.value) : null,
    })
    reviseFor.value = null
    reviseText.value = ''
    toast(tr('已生成新版本，并设为当前版本'))
    await load()
  } catch (e) {
    toast(errText(e, tr('修改失败')))
  } finally {
    busy.value = false
  }
}
async function restore(r: Run) {
  try {
    await post(`/runs/${r.id}/restore`)
    toast(tr('已回滚到版本 #{0}', r.id))
    await load()
  } catch (e) {
    toast(errText(e, tr('回滚失败')))
  }
}
function togglePick(r: Run) {
  const p = pick.value.filter((id) => id !== r.id)
  if (p.length === pick.value.length) {
    const sameTask = p.filter((id) => runs.value?.find((x) => x.id === id)?.task_id === r.task_id)
    pick.value = [...sameTask, r.id].slice(-2)
  } else pick.value = p
}
const pair = computed(() => {
  if (pick.value.length !== 2 || !runs.value) return null
  const [a, b] = pick.value
    .map((id) => runs.value!.find((x) => x.id === id)!)
    .sort((x, y) => x.id - y.id)
  return { a, b, lines: diffLines(a.content, b.content) }
})
const diffStat = computed(() => {
  const l = pair.value?.lines ?? []
  return { add: l.filter((x) => x.kind === 'add').length, del: l.filter((x) => x.kind === 'del').length }
})
</script>

<template>
  <div class="page">
    <div class="chead">
      <div class="t"><div class="n">{{ t('results') }}</div><div class="s">{{ tr('每次运行的结果都保留，可以换模型重跑后对比') }}</div></div>
    </div>
    <div class="pbody"><div class="in">
      <SegNav :items="[{ name: 'results', label: tr('结果') }, { name: 'tasks', label: t('tasks') }]" />
      <div class="row bar">
        <select v-model="filter" class="field" :aria-label="tr('按任务筛选')">
          <option value="">{{ assistantId ? tr('这个助手的全部任务') : tr('全部任务') }}</option>
          <option v-for="x in tasks.filter((x) => !assistantId || x.assistant_id === assistantId)" :key="x.id" :value="String(x.id)">{{ x.title }}</option>
        </select>
        <button class="round" :aria-label="tr('刷新')" @click="reload"><Icon name="refresh" :size="20" /></button>
      </div>
      <p v-if="pick.length === 1" class="tip">{{ tr('再选一个同任务的版本，就能并排对比。') }}</p>
      <section v-if="pair" class="cmp">
        <header>
          <div class="l"><div class="k">{{ tr('对比 #') }}{{ pair.a.id }} → #{{ pair.b.id }}</div>
            <div class="d">{{ pair.a.model ?? '—' }} → {{ pair.b.model ?? '—' }} {{ tr('· 新增') }} {{ diffStat.add }} {{ tr('行 · 删除') }} {{ diffStat.del }} {{ tr('行') }}</div></div>
          <button class="round sm" :aria-label="tr('关闭对比')" @click="pick = []"><Icon name="close" :size="18" /></button>
        </header>
        <div class="dl"><div v-for="(l, i) in pair.lines" :key="i" :class="l.kind"><span class="g">{{ l.kind === 'add' ? '+' : l.kind === 'del' ? '−' : ' ' }}</span>{{ l.text || ' ' }}</div></div>
      </section>
      <p v-if="!runs" class="empty">{{ tr('加载中…') }}</p>
      <p v-else-if="!shown.length" class="empty">{{ tr('还没有结果。去“定时任务”里建一个，或点“立即运行”。') }}</p>
      <article v-for="r in shown" :id="`run-${r.id}`" :key="r.id" class="res" :data-pay="r.pay_mode ?? undefined" :class="{ shared: r.pay_mode }">
        <header>
          <Mascot v-if="faceOf(r)" :name="faceOf(r)!.avatar" :size="36" />
          <div class="l">
            <div class="k">{{ r.task_title }} <span class="v">#{{ r.id }}</span></div>
            <div class="d"><template v-if="faceOf(r)">{{ sysText(faceOf(r)!.name) }} · </template>{{ triggerText[r.trigger] ?? r.trigger }} · {{ relTime(r.started_at) }} · {{ r.model ?? '—' }}
              <template v-if="r.cost != null"> · {{ fmtTokens(r.cost) }} token</template>
              <template v-if="r.fetches">{{ ' ' }}{{ tr('· 联网') }} {{ r.fetches }} {{ tr('次') }}</template>
            </div>
          </div>
          <span v-if="r.current" class="cur">{{ tr('当前') }}</span>
          <span v-if="r.pay_mode" class="pay">{{ payLabel(r.pay_mode) }}<template v-if="r.recipients > 1"> · {{ r.recipients }} {{ tr('人') }}</template></span>
          <span class="status" :class="r.status">{{ statusText[r.status] ?? r.status }}</span>
        </header>
        <p v-if="r.parent_id" class="from"><Icon name="edit" :size="14" />{{ tr('改自 #{0}：{1}', r.parent_id, r.instruction ?? '') }}</p>
        <p v-if="r.error" class="err">{{ r.error }}</p>
        <div v-if="r.content" class="md body" :class="{ clip: !open.has(r.id) }" v-html="renderMarkdown(r.content)" />
        <footer v-if="r.content || r.status !== 'running'">
          <button v-if="r.content" class="lnk" @click="toggle(r.id)">{{ open.has(r.id) ? tr('收起') : tr('展开全文') }}</button>
          <span class="sp" />
          <button v-if="r.status === 'done' && r.content" class="lnk" @click="shareFor = r.id"><Icon name="share" :size="16" />{{ tr('分享') }}</button>
          <button v-if="r.content" class="lnk" @click="copy(r)"><Icon name="copy" :size="16" />{{ tr('复制') }}</button>
          <button v-if="r.content" class="lnk" :class="{ on: pick.includes(r.id) }" @click="togglePick(r)">{{ pick.includes(r.id) ? tr('已选对比') : tr('对比') }}</button>
          <button v-if="r.status === 'done' && r.content" class="lnk" @click="reviseFor = reviseFor === r.id ? null : r.id"><Icon name="edit" :size="16" />{{ tr('改一改') }}</button>
          <button v-if="r.status === 'done' && !r.current && r.content" class="lnk" @click="restore(r)">{{ tr('设为当前') }}</button>
          <button class="lnk" @click="rerunFor = rerunFor === r.id ? null : r.id"><Icon name="refresh" :size="16" />{{ tr('重跑') }}</button>
        </footer>
        <div v-if="reviseFor === r.id" class="rv">
          <textarea v-model="reviseText" class="field" rows="3" maxlength="2000" :placeholder="tr('比如：第二条写详细一点，去掉最后一段')" />
          <div class="row rr">
            <select v-model="reviseModel" class="field" :aria-label="tr('模型')">
              <option value="">{{ tr('默认模型') }}</option>
              <option v-for="m in models" :key="m.id" :value="m.id">{{ m.label }} · ×{{ m.multiplier }}</option>
            </select>
            <button class="btn pri" :disabled="busy" @click="revise(r)">{{ busy ? tr('修改中…') : tr('生成新版本') }}</button>
          </div>
          <p class="hint">{{ tr('只改你说的部分，其余保持原样。新版本由你的额度支付。') }}</p>
        </div>
        <div v-if="rerunFor === r.id" class="row rr">
          <select v-model="rerunModel" class="field" :aria-label="tr('模型')">
            <option value="">{{ tr('默认模型') }}</option>
            <option v-for="m in models" :key="m.id" :value="m.id">{{ m.label }} · ×{{ m.multiplier }}</option>
          </select>
          <button class="btn pri" @click="rerun(r)">{{ tr('重跑') }}</button>
        </div>
      </article>
    </div></div>
    <PublishForm v-if="shareFor" :key="shareFor" :source="{ source: 'run', id: shareFor }" @close="shareFor = null" @done="shareFor = null" />
  </div>
</template>

<style scoped>
.round.sm { color:var(--text-2); }
.bar { margin-bottom:12px; flex-wrap:nowrap; }
.bar .field { flex:1; }
.res { background:var(--surface); border:1px solid var(--line); border-radius:16px; padding:14px; margin-bottom:12px; display:flex; flex-direction:column; gap:10px; min-width:0; }
.res.shared { border-left:4px solid var(--p); }
header { display:flex; gap:8px; align-items:flex-start; }
header .l { flex:1; min-width:0; }
header .k { font-weight:600; }
header .v { font-weight:400; font-size:12px; color:var(--text-3); }
header .d { font-size:12px; color:var(--text-3); }
.body { font-size:14px; overflow-wrap:anywhere; }
.body.clip { max-height:7.5em; overflow:hidden; mask-image:linear-gradient(#000 60%, transparent); }
.md :deep(p) { margin:0 0 6px; }
.md :deep(ul), .md :deep(ol) { padding-left:20px; margin:0 0 6px; }
.md :deep(pre) { background:var(--raise); padding:10px; border-radius:10px; overflow-x:auto; }
footer { display:flex; flex-wrap:wrap; gap:6px 12px; align-items:center; }
.sp { flex:1; }
.lnk { white-space:nowrap; display:inline-flex; gap:4px; align-items:center; font-size:13px; color:var(--accent); }
.rr { flex-wrap:nowrap; }
.rr .field { flex:1; }
.cur { font-size:12px; padding:2px 8px; border-radius:999px; background:var(--accent-soft); color:var(--accent); white-space:nowrap; }
.from { display:flex; gap:6px; align-items:center; font-size:13px; color:var(--text-3); margin:0; overflow-wrap:anywhere; }
.lnk.on { font-weight:600; text-decoration:underline; }
.rv { display:flex; flex-direction:column; gap:8px; }
.rv textarea { resize:vertical; font:inherit; }
.hint, .tip { font-size:12px; color:var(--text-3); margin:0; }
.tip { margin:0 0 10px; }
.cmp { background:var(--surface); border:1px solid var(--line); border-radius:16px; padding:14px; margin-bottom:14px; display:flex; flex-direction:column; gap:10px; }
.dl { font-family:ui-monospace, Menlo, monospace; font-size:13px; line-height:1.6; max-height:50vh; overflow:auto; border-radius:10px; background:var(--raise); padding:8px 0; }
.dl > div { padding:0 10px; white-space:pre-wrap; overflow-wrap:anywhere; }
.dl .g { display:inline-block; width:1.2em; color:var(--text-3); user-select:none; }
.dl .add { background:var(--accent-soft); color:var(--accent); }
.dl .del { background:var(--danger-bg); color:var(--danger); text-decoration:line-through; text-decoration-thickness:1px; }
</style>
