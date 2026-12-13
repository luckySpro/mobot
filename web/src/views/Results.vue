<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { useRoute } from 'vue-router'
import Icon from '../components/Icon.vue'
import { get, post } from '../api'
import { errText, relTime, statusText, triggerText } from '../store'
import { toast } from '../session'
import { renderMarkdown } from '../md'
import { payLabel, t } from '../i18n'
import type { Run } from '../api/types/Run'
import type { Task } from '../api/types/Task'
import type { ModelOption } from '../api/types/ModelOption'

const route = useRoute()
const runs = ref<Run[] | null>(null)
const tasks = ref<Task[]>([])
const models = ref<ModelOption[]>([])
const filter = ref<string>(route.query.task ? String(route.query.task) : '')
const open = ref<Set<number>>(new Set())
const rerunFor = ref<number | null>(null)
const rerunModel = ref('')

async function load() {
  const q = filter.value ? `?task_id=${filter.value}&limit=200` : '?limit=200'
  runs.value = await get<Run[]>(`/runs${q}`)
}
watch(filter, () => load().catch(() => toast('加载失败')))
onMounted(async () => {
  tasks.value = await get<Task[]>('/tasks').catch(() => [])
  models.value = await get<ModelOption[]>('/models').catch(() => [])
  await load().catch(() => toast('加载失败'))
})
const shown = computed(() => runs.value?.filter((r) => r.status !== 'running' || true) ?? [])

function toggle(id: number) {
  const s = new Set(open.value)
  if (s.has(id)) s.delete(id)
  else s.add(id)
  open.value = s
}
async function copy(r: Run) {
  try {
    await navigator.clipboard.writeText(r.content)
    toast('已复制')
  } catch {
    toast('复制失败')
  }
}
async function rerun(r: Run) {
  try {
    await post(`/tasks/${r.task_id}/run`, { model_id: rerunModel.value ? Number(rerunModel.value) : null })
    rerunFor.value = null
    toast('已开始重跑，完成后出现在列表顶部')
    setTimeout(() => load(), 2000)
    setTimeout(() => load(), 8000)
  } catch (e) {
    toast(errText(e, '重跑失败'))
  }
}
</script>

<template>
  <div class="page">
    <div class="chead">
      <RouterLink :to="{ name: 'home' }" class="round sm back" :aria-label="t('back')"><Icon name="back" /></RouterLink>
      <div class="t"><div class="n">{{ t('results') }}</div><div class="s">每次运行的结果都保留，可以换模型重跑后对比</div></div>
    </div>
    <div class="pbody"><div class="in">
      <div class="row bar">
        <select v-model="filter" class="field" aria-label="按任务筛选">
          <option value="">全部任务</option>
          <option v-for="x in tasks" :key="x.id" :value="String(x.id)">{{ x.title }}</option>
        </select>
        <button class="round" aria-label="刷新" @click="load"><Icon name="refresh" :size="20" /></button>
      </div>
      <p v-if="!runs" class="empty">加载中…</p>
      <p v-else-if="!shown.length" class="empty">还没有结果。去“定时任务”里建一个，或点“立即运行”。</p>
      <article v-for="r in shown" :key="r.id" class="res" :data-pay="r.pay_mode ?? undefined" :class="{ shared: r.pay_mode }">
        <header>
          <div class="l">
            <div class="k">{{ r.task_title }} <span class="v">#{{ r.id }}</span></div>
            <div class="d">{{ triggerText[r.trigger] ?? r.trigger }} · {{ relTime(r.started_at) }} · {{ r.model ?? '—' }}
              <template v-if="r.cost != null"> · {{ r.cost }} token</template>
              <template v-if="r.fetches"> · 联网 {{ r.fetches }} 次</template>
            </div>
          </div>
          <span v-if="r.pay_mode" class="pay">{{ payLabel(r.pay_mode) }}<template v-if="r.recipients > 1"> · {{ r.recipients }} 人</template></span>
          <span class="status" :class="r.status">{{ statusText[r.status] ?? r.status }}</span>
        </header>
        <p v-if="r.error" class="err">{{ r.error }}</p>
        <div v-if="r.content" class="md body" :class="{ clip: !open.has(r.id) }" v-html="renderMarkdown(r.content)" />
        <footer v-if="r.content || r.status !== 'running'">
          <button v-if="r.content" class="lnk" @click="toggle(r.id)">{{ open.has(r.id) ? '收起' : '展开全文' }}</button>
          <span class="sp" />
          <button v-if="r.content" class="lnk" @click="copy(r)"><Icon name="copy" :size="16" />复制</button>
          <button class="lnk" @click="rerunFor = rerunFor === r.id ? null : r.id"><Icon name="refresh" :size="16" />换模型重跑</button>
        </footer>
        <div v-if="rerunFor === r.id" class="row rr">
          <select v-model="rerunModel" class="field" aria-label="模型">
            <option value="">默认模型</option>
            <option v-for="m in models" :key="m.id" :value="m.id">{{ m.label }}（×{{ m.multiplier }}）</option>
          </select>
          <button class="btn pri" @click="rerun(r)">重跑</button>
        </div>
      </article>
    </div></div>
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
footer { display:flex; gap:12px; align-items:center; }
.sp { flex:1; }
.lnk { display:inline-flex; gap:4px; align-items:center; font-size:13px; color:var(--accent); }
.rr { flex-wrap:nowrap; }
.rr .field { flex:1; }
</style>
