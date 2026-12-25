<script setup lang="ts">
import { computed, onMounted, reactive, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import Icon from '../components/Icon.vue'
import { del, get, post, put } from '../api'
import { errText, fmtTokens, loadAssistants, loadConvs, relTime, schedText, statusText, store, sysText, triggerText } from '../store'
import { toast } from '../session'
import { t, tr } from '../i18n'
import type { Task } from '../api/types/Task'
import type { Skill } from '../api/types/Skill'
import type { Run } from '../api/types/Run'
import type { Share } from '../api/types/Share'
import type { DiscoverPage } from '../api/types/DiscoverPage'
import type { ModelOption } from '../api/types/ModelOption'

const route = useRoute()
const router = useRouter()
const isNew = computed(() => route.params.id === 'new')
/** 每日摘要：材料由系统收集，不联网，也不能分享。 */
const digest = computed(() => task.value?.kind === 'digest')
const task = ref<Task | null>(null)
const skills = ref<Skill[]>([])
const runs = ref<Run[]>([])
const models = ref<ModelOption[]>([])
const cats = ref<string[]>([])
const err = ref('')
const busy = ref(false)
const confirmDel = ref(false)
const shareOpen = ref(false)
const share = reactive({ title: '', description: '', category: '', price: 0, allow_copy: false })
/** 付费订阅开放时的规则。 */
const paid = ref<{ max: number; fee: number } | null>(null)

type Kind = 'daily' | 'weekdays' | 'weekly' | 'interval' | 'once'
const f = reactive({
  assistant_id: null as number | null, title: '', prompt: '', skill_id: '' as string | number, kind: 'daily' as Kind,
  time: '09:00', days: [1] as number[], minutes: 60, at: '', timezone: Intl.DateTimeFormat().resolvedOptions().timeZone || '',
  enabled: true, use_web: false, notify_url: '', notify_hint: null as string | null,
  confirm_web: 'none', review_mode: 'none', review_left: 0,
})
const kinds: { id: Kind; label: string }[] = [
  { id: 'daily', label: tr('每天') }, { id: 'weekdays', label: tr('工作日') }, { id: 'weekly', label: tr('每周') },
  { id: 'interval', label: tr('每隔') }, { id: 'once', label: tr('只一次') },
]
const W = [tr('一'), tr('二'), tr('三'), tr('四'), tr('五'), tr('六'), tr('日')]

function fill(x: Task) {
  task.value = x
  const s = x.schedule
  Object.assign(f, {
    assistant_id: x.assistant_id, title: x.title, prompt: x.prompt, skill_id: x.skill_id ?? '', kind: s.kind, timezone: x.timezone,
    enabled: x.enabled, use_web: x.use_web, notify_url: '', notify_hint: x.notify_hint,
    confirm_web: x.confirm_web, review_mode: x.review_mode, review_left: x.review_left,
  })
  if (s.kind === 'interval') f.minutes = s.minutes
  else if (s.kind === 'once') f.at = s.at.replace(' ', 'T')
  else f.time = s.time
  if (s.kind === 'weekly') f.days = [...s.days]
  share.title = x.title
}

function schedule() {
  switch (f.kind) {
    case 'interval': return { kind: 'interval', minutes: Number(f.minutes) }
    case 'once': return { kind: 'once', at: f.at.replace('T', ' ') }
    case 'weekly': return { kind: 'weekly', time: f.time, days: f.days }
    default: return { kind: f.kind, time: f.time }
  }
}

async function load() {
  skills.value = await get<Skill[]>('/skills').catch(() => [])
  models.value = await get<ModelOption[]>('/models').catch(() => [])
  if (isNew.value) {
    const q = route.query
    if (!store.assistants.length) await loadAssistants().catch(() => {})
    f.assistant_id = Number(q.assistant) || (store.assistants.find((a) => a.is_primary)?.id ?? null)
    if (q.title) f.title = String(q.title)
    if (q.prompt) f.prompt = String(q.prompt)
    if (q.time) f.time = String(q.time)
    if (q.web) f.use_web = true
    if (q.skill) f.skill_id = Number(q.skill)
    if (q.review === 'first' || q.review === 'always') f.review_mode = String(q.review)
    return
  }
  fill(await get<Task>(`/tasks/${route.params.id}`))
  loadRuns()
}
async function loadRuns() {
  if (task.value) runs.value = await get<Run[]>(`/runs?task_id=${task.value.id}&limit=5`).catch(() => [])
}

async function save() {
  err.value = ''
  busy.value = true
  const body = {
    assistant_id: f.assistant_id, title: f.title, prompt: f.prompt, skill_id: f.skill_id === '' ? null : Number(f.skill_id), schedule: schedule(),
    timezone: f.timezone || null, enabled: f.enabled, use_web: f.use_web,
    notify_url: f.notify_url.trim() ? f.notify_url.trim() : null,
    confirm_web: f.use_web ? f.confirm_web : 'none', review_mode: f.review_mode,
  }
  try {
    const x = isNew.value ? await post<Task>('/tasks', body) : await put<Task>(`/tasks/${task.value!.id}`, body)
    fill(x)
    loadConvs()
    toast(isNew.value ? tr('已创建') : tr('已保存'))
    if (isNew.value) router.replace({ name: 'task', params: { id: x.id } })
  } catch (e) {
    err.value = errText(e, tr('保存失败'))
  } finally {
    busy.value = false
  }
}
async function clearNotify() {
  if (!task.value) return
  f.notify_url = ''
  const body = { ...(await get<Task>(`/tasks/${task.value.id}`)) }
  try {
    fill(await put<Task>(`/tasks/${task.value.id}`, { title: body.title, prompt: body.prompt, skill_id: body.skill_id, schedule: body.schedule, timezone: body.timezone, enabled: body.enabled, use_web: body.use_web, notify_url: '' }))
    toast(tr('已移除推送地址'))
  } catch (e) {
    toast(errText(e))
  }
}

const runModel = ref<string>('')
async function runNow() {
  if (!task.value) return
  try {
    await post(`/tasks/${task.value.id}/run`, { model_id: runModel.value ? Number(runModel.value) : null })
    toast(tr('已开始运行，结果会发到助手的对话里'))
    setTimeout(loadRuns, 1500)
    setTimeout(loadRuns, 6000)
  } catch (e) {
    toast(errText(e, tr('运行失败')))
  }
}

async function remove() {
  if (!confirmDel.value) {
    confirmDel.value = true
    setTimeout(() => (confirmDel.value = false), 3000)
    return
  }
  try {
    await del(`/tasks/${task.value!.id}`)
  } catch (e) {
    return toast(errText(e))
  }
  loadConvs()
  toast(tr('已删除'))
  router.replace({ name: 'tasks' })
}

/** 新分享，或修改已有的分享。 */
async function openShare() {
  try {
    const d = await get<DiscoverPage>('/discover')
    const cur = task.value?.share_id ? await get<Share>(`/shares/${task.value.share_id}`) : null
    cats.value = d.categories
    paid.value = d.paid_enabled ? { max: d.price_max, fee: d.fee_percent } : null
    if (cur) Object.assign(share, { title: cur.title, description: cur.description, category: cur.category, price: cur.price, allow_copy: cur.allow_copy })
    else {
      share.category ||= d.categories[0] ?? ''
      share.title ||= f.title
    }
    shareOpen.value = true
  } catch (e) {
    toast(errText(e, tr('加载失败')))
  }
}
async function doShare() {
  const id = task.value!.share_id
  const body = { task_id: task.value!.id, ...share, price: Number(share.price) || 0 }
  try {
    if (id) await put(`/shares/${id}`, body)
    else await post('/shares', body)
    shareOpen.value = false
    fill(await get<Task>(`/tasks/${task.value!.id}`))
    toast(id ? tr('已更新') : tr('已分享到发现'))
  } catch (e) {
    toast(errText(e, tr('分享失败')))
  }
}
async function unshare() {
  if (!task.value?.share_id) return
  try {
    await del(`/shares/${task.value.share_id}`)
    fill(await get<Task>(`/tasks/${task.value.id}`))
    toast(tr('已停止分享，订阅者会收到说明'))
  } catch (e) {
    toast(errText(e))
  }
}

function toggleDay(d: number) {
  f.days = f.days.includes(d) ? f.days.filter((x) => x !== d) : [...f.days, d].sort()
}
onMounted(() => load().catch((e) => toast(errText(e, tr('加载失败')))))
</script>

<template>
  <div class="page">
    <div class="chead">
      <RouterLink :to="{ name: 'tasks' }" class="round sm" :aria-label="t('back')"><Icon name="back" /></RouterLink>
      <div class="t"><div class="n">{{ isNew ? tr('新建定时任务') : f.title }}</div><div class="s">{{ task ? schedText(task.schedule_text) : tr('定好时间和要做的事') }}</div></div>
      <RouterLink v-if="task?.assistant_id" :to="{ name: 'assistant', params: { id: task.assistant_id } }" class="btn sec">{{ tr('打开对话') }}</RouterLink>
    </div>
    <div class="pbody"><div class="in">
      <form class="group form" @submit.prevent="save">
        <label>{{ tr('名称') }}<input v-model="f.title" class="field" maxlength="40" :placeholder="tr('如 每日早报')"></label>
        <label>{{ tr('交给哪个助手') }}
          <select v-model="f.assistant_id" class="field"><option v-for="a in store.assistants" :key="a.id" :value="a.id">{{ sysText(a.name) }}</option></select>
        </label>
        <label>{{ digest ? tr('对摘要的要求') : tr('每次要做什么') }}<textarea v-model="f.prompt" class="field" rows="4" :placeholder="tr('写清楚要整理什么、发给谁看、格式要求')" /></label>
        <label>{{ tr('使用技能') }}
          <select v-model="f.skill_id" class="field">
            <option value="">{{ tr('不使用') }}</option>
            <option v-for="s in skills" :key="s.id" :value="s.id">{{ tr('{0}（{1} 类）', s.name, s.class) }}</option>
          </select>
        </label>
        <div class="lbl">{{ tr('什么时候运行') }}
          <div class="seg"><button v-for="k in kinds" :key="k.id" type="button" :class="{ on: f.kind === k.id }" @click="f.kind = k.id">{{ k.label }}</button></div>
        </div>
        <div v-if="f.kind === 'weekly'" class="row days">
          <button v-for="(w, i) in W" :key="w" type="button" class="day" :class="{ on: f.days.includes(i + 1) }" @click="toggleDay(i + 1)">{{ w }}</button>
        </div>
        <div class="row">
          <label v-if="['daily', 'weekdays', 'weekly'].includes(f.kind)" class="grow">{{ tr('时间') }}<input v-model="f.time" type="time" class="field"></label>
          <label v-if="f.kind === 'interval'" class="grow">{{ tr('间隔（分钟）') }}<input v-model="f.minutes" type="number" min="1" class="field"></label>
          <label v-if="f.kind === 'once'" class="grow">{{ tr('日期时间') }}<input v-model="f.at" type="datetime-local" class="field"></label>
          <label class="grow">{{ tr('时区') }}<input v-model="f.timezone" class="field" placeholder="Asia/Taipei"></label>
        </div>
        <label v-if="!digest" class="check"><input v-model="f.use_web" type="checkbox">{{ tr('允许联网查资料（按设置中心的白名单，内网地址一律禁止）') }}</label>
        <label v-if="!digest && f.use_web">{{ tr('联网前先问我') }}
          <select v-model="f.confirm_web" class="field">
            <option value="none">{{ tr('不用问') }}</option>
            <option value="credentials">{{ tr('要用我的凭证时问我') }}</option>
            <option value="all">{{ tr('每次联网都问我') }}</option>
          </select>
        </label>
        <label>{{ tr('结果先给我看') }}
          <select v-model="f.review_mode" class="field">
            <option value="none">{{ tr('不用，直接送达') }}</option>
            <option value="first">{{ tr('前几次先给我看') }}</option>
            <option value="always">{{ tr('每次都先给我看') }}</option>
          </select>
          <small v-if="f.review_mode === 'first' && task" class="hintline">{{ tr('还要审核 {0} 次', f.review_left) }}</small>
        </label>
        <p v-if="f.confirm_web !== 'none' || f.review_mode !== 'none'" class="hintline">{{ tr('需要你确认时，任务会停下来，在“审批”里等你处理，并推送通知；超时没处理这次运行就作废。') }}</p>
        <label>{{ tr('完成后推送到（可选）') }}
          <input v-model="f.notify_url" class="field" :placeholder="f.notify_hint ? tr('已设置 {0}，留空不变', f.notify_hint) : tr('飞书 / 企业微信 / 钉钉机器人地址')">
          <span v-if="f.notify_hint" class="hintline">{{ tr('已设置') }} {{ f.notify_hint }} · <a href="#" @click.prevent="clearNotify">{{ tr('移除') }}</a></span>
        </label>
        <label class="check"><input v-model="f.enabled" type="checkbox">{{ tr('启用') }}</label>
        <p v-if="err" class="err">{{ err }}</p>
        <div class="acts">
          <button v-if="task" type="button" class="btn danger" @click="remove">{{ confirmDel ? tr('再点一次确认删除') : t('delete') }}</button>
          <span class="sp" />
          <button class="btn pri" :disabled="busy">{{ isNew ? tr('创建') : t('save') }}</button>
        </div>
      </form>

      <template v-if="task">
        <div class="gtitle">{{ tr('运行') }}</div>
        <div class="group form">
          <div class="row">
            <select v-model="runModel" class="field grow" :aria-label="tr('模型')">
              <option value="">{{ tr('默认模型') }}</option>
              <option v-for="m in models" :key="m.id" :value="m.id">{{ m.label }} · ×{{ m.multiplier }}</option>
            </select>
            <button class="btn pri" @click="runNow"><Icon name="play" :size="16" />{{ tr('立即运行') }}</button>
          </div>
          <p class="hintline">{{ tr('选择其他模型就是“换模型重跑”，每次结果都保存在结果库里，可以对比。') }}</p>
        </div>

        <div v-if="!digest" class="gtitle">{{ tr('分享到发现') }}</div>
        <div v-if="!digest" class="group form">
          <template v-if="task.share_id">
            <p>{{ tr('这个任务已经分享。订阅的人会在每次运行后收到同一份结果，不重复消耗算力。') }}</p>
            <div class="acts"><RouterLink :to="{ name: 'share', params: { id: task.share_id } }" class="btn sec">{{ tr('去发现页查看') }}</RouterLink><button class="btn sec" @click="openShare">{{ tr('修改') }}</button><button class="btn danger" @click="unshare">{{ tr('停止分享') }}</button></div>
          </template>
          <template v-else>
            <p class="muted">{{ tr('分享后别人可以订阅，每次运行一次、结果发给所有订阅者。默认由订阅者平摊费用，管理员可以按能力调整。分享后，这个任务不再使用你的记忆和私人凭证；最近一次更新会作为样例公开。') }}</p>
            <div class="acts"><button class="btn sec" @click="openShare"><Icon name="share" :size="16" />{{ tr('分享') }}</button></div>
          </template>
        </div>

        <div class="gtitle">{{ tr('最近运行') }} <RouterLink :to="{ name: 'results', query: { task: task.id } }">{{ tr('全部') }}</RouterLink> <RouterLink :to="{ name: 'chat', params: { id: task.conversation_id } }">{{ tr('完整记录') }}</RouterLink></div>
        <div class="group">
          <div v-for="r in runs" :key="r.id" class="item">
            <div class="l">
              <div class="k">{{ triggerText[r.trigger] ?? r.trigger }} · {{ r.model ?? '—' }}</div>
              <div class="d">{{ relTime(r.started_at) }}<template v-if="r.cost != null"> · {{ fmtTokens(r.cost) }} token</template><template v-if="r.recipients > 1">{{ ' ' }}{{ tr('· 发给') }} {{ r.recipients }} {{ tr('人') }}</template><template v-if="r.error"> · {{ r.error }}</template></div>
            </div>
            <span class="status" :class="r.status">{{ statusText[r.status] ?? r.status }}</span>
          </div>
          <p v-if="!runs.length" class="empty">{{ tr('还没有运行过') }}</p>
        </div>
      </template>
    </div></div>

    <div v-if="shareOpen" class="dialog-scrim" @click.self="shareOpen = false">
      <form class="dialog" @submit.prevent="doShare">
        <h3>{{ tr('分享到发现') }}</h3>
        <div class="form">
          <label>{{ tr('标题') }}<input v-model="share.title" class="field" maxlength="40"></label>
          <label>{{ tr('简介') }}<textarea v-model="share.description" class="field" rows="3" maxlength="300" :placeholder="tr('一两句话说明能得到什么')" /></label>
          <label>{{ tr('分类') }}<select v-model="share.category" class="field"><option v-for="c in cats" :key="c" :value="c">{{ sysText(c) }}</option></select></label>
          <label v-if="paid">{{ tr('订阅价格（每次更新多少 token）') }}<input v-model="share.price" type="number" min="0" :max="paid.max" class="field">
            <span class="hintline">{{ tr('填 0 表示不收费，费用按默认方式分担。收费时，模型费用由你付，订阅者付的 token 归你') }}{{ paid.fee ? tr('（平台抽成 {0}%）', paid.fee) : '' }}{{ tr('。手动运行不收费；涨价或改时间后，订阅者要重新确认。') }}</span></label>
          <label class="check"><input v-model="share.allow_copy" type="checkbox">{{ tr('允许别人复制（会公开完整的提示词和技能内容）') }}</label>
          <div class="acts"><button type="button" class="btn sec" @click="shareOpen = false">{{ t('cancel') }}</button><button class="btn pri">{{ task?.share_id ? t('save') : tr('分享') }}</button></div>
        </div>
      </form>
    </div>
  </div>
</template>

<style scoped>
.round.sm { color:var(--text-2); }
.grow { flex:1 1 160px; }
.sp { flex:1; }
.days.row { gap:6px; }
.day { flex:none; width:38px; height:38px; border-radius:50%; background:var(--raise); color:var(--text-2); font-size:14px; }
.day.on { background:var(--accent); color:var(--on-accent); font-weight:600; }
.form p { font-size:14px; color:var(--text-2); }
.gtitle a { margin-left:6px; font-size:12px; }
</style>
