<script setup lang="ts">
import { onMounted, reactive, ref } from 'vue'
import Icon from '../components/Icon.vue'
import { del, get, post, put } from '../api'
import { errText, relTime } from '../store'
import { toast } from '../session'
import { t, tr } from '../i18n'
import type { Skill } from '../api/types/Skill'
import type { SkillTrialResult } from '../api/types/SkillTrialResult'
import { useConfirm } from '../confirm'
import { renderMarkdown } from '../md'

const list = ref<Skill[] | null>(null)
const mode = ref<'paste' | 'git' | 'zip'>('paste')
const text = ref('')
const url = ref('')
const zipFile = ref<File | null>(null)
const busy = ref(false)
const err = ref('')
const editing = ref<number | null>(null)
const ed = reactive({ name: '', description: '', body: '' })
const { armed: confirmDel, confirmed } = useConfirm()
const trialFor = ref<number | null>(null)
const trialInput = ref('')
const trialBusy = ref(false)
const trialRes = ref<SkillTrialResult | null>(null)

const classText: Record<string, string> = { A: tr('纯提示词'), B: tr('带脚本'), C: tr('需外部服务') }

async function load() {
  list.value = await get<Skill[]>('/skills')
}
onMounted(() => load().catch(() => toast(tr('加载失败'))))

function onFile(e: Event) {
  zipFile.value = (e.target as HTMLInputElement).files?.[0] ?? null
}
function toBase64(f: File): Promise<string> {
  return new Promise((res, rej) => {
    const r = new FileReader()
    r.onload = () => res(String(r.result).split(',')[1] ?? '')
    r.onerror = () => rej(r.error)
    r.readAsDataURL(f)
  })
}

async function doImport() {
  err.value = ''
  busy.value = true
  try {
    let body: unknown
    if (mode.value === 'paste') body = { source: 'paste', text: text.value }
    else if (mode.value === 'git') body = { source: 'git', url: url.value }
    else {
      if (!zipFile.value) throw new Error(tr('请选择 zip 文件'))
      if (zipFile.value.size > 3 * 1024 * 1024) throw new Error(tr('zip 太大（超过 3 MB）'))
      body = { source: 'zip', name: zipFile.value.name, data: await toBase64(zipFile.value) }
    }
    const s = await post<Skill>('/skills', body)
    text.value = ''
    url.value = ''
    zipFile.value = null
    await load()
    toast(tr('已导入“{0}”', s.name))
  } catch (e) {
    err.value = errText(e, tr('导入失败'))
  } finally {
    busy.value = false
  }
}

function edit(s: Skill) {
  editing.value = editing.value === s.id ? null : s.id
  Object.assign(ed, { name: s.name, description: s.description, body: s.body })
}
async function saveEdit(id: number) {
  try {
    await put(`/skills/${id}`, ed)
    editing.value = null
    await load()
    toast(tr('已保存'))
  } catch (e) {
    toast(errText(e, tr('保存失败')))
  }
}
async function remove(id: number) {
  if (!confirmed(id)) return
  try {
    await del(`/skills/${id}`)
    await load()
    toast(tr('已删除'))
  } catch (e) {
    toast(errText(e))
  }
}
function openTrial(s: Skill) {
  trialFor.value = trialFor.value === s.id ? null : s.id
  trialRes.value = null
}
async function runTrial(id: number) {
  trialBusy.value = true
  trialRes.value = null
  try {
    trialRes.value = await post<SkillTrialResult>(`/skills/${id}/trial`, { input: trialInput.value })
  } catch (e) {
    toast(errText(e, tr('试运行失败')))
  } finally {
    trialBusy.value = false
  }
}
</script>

<template>
  <div class="page">
    <div class="chead">
      <RouterLink :to="{ name: 'me' }" class="round sm" :aria-label="t('back')"><Icon name="back" /></RouterLink>
      <div class="t"><div class="n">{{ t('skills') }}</div><div class="s">{{ tr('导入 SKILL.md，在对话里输入“/技能名”或在定时任务里选用') }}</div></div>
    </div>
    <div class="pbody"><div class="in">
      <div class="group form">
        <div class="seg">
          <button :class="{ on: mode === 'paste' }" @click="mode = 'paste'">{{ tr('粘贴') }}</button>
          <button :class="{ on: mode === 'git' }" @click="mode = 'git'">GitHub</button>
          <button :class="{ on: mode === 'zip' }" @click="mode = 'zip'">{{ tr('zip 包') }}</button>
        </div>
        <textarea v-if="mode === 'paste'" v-model="text" class="field" rows="6" :placeholder="tr('---\nname: daily-brief\ndescription: 用三点概括\n---\n正文：告诉模型怎么做')" />
        <input v-else-if="mode === 'git'" v-model="url" class="field" :placeholder="tr('https://github.com/用户/仓库/tree/main/skills/xxx')">
        <label v-else class="file"><Icon name="upload" :size="18" />{{ zipFile ? zipFile.name : tr('选择 zip 文件（最大 3 MB）') }}<input type="file" accept=".zip,application/zip" hidden @change="onFile"></label>
        <p class="hintline">{{ tr('导入时会扫描危险命令并提示。带脚本的技能（B 类）在管理员开启沙箱后，脚本在隔离容器里运行，不能联网。') }}</p>
        <p v-if="err" class="err">{{ err }}</p>
        <div class="acts"><button class="btn pri" :disabled="busy" @click="doImport">{{ tr('导入') }}</button></div>
      </div>

      <div class="gtitle">{{ tr('我的技能') }}</div>
      <p v-if="!list" class="empty">{{ tr('加载中…') }}</p>
      <div v-else class="group">
        <div v-for="s in list" :key="s.id" class="sk">
          <div class="item">
            <span class="cls" :class="'c' + s.class">{{ s.class }}</span>
            <div class="l">
              <div class="k">/{{ s.name }} <span class="tag">{{ classText[s.class] }}</span></div>
              <div class="d">{{ s.description || tr('没有简介') }} · {{ s.source === 'git' ? 'GitHub' : s.source === 'zip' ? 'zip' : s.source === 'chat' ? tr('来自对话') : tr('粘贴') }} · {{ relTime(s.updated_at) }}</div>
            </div>
            <div class="ib"><button class="round sm" :class="{ on: trialFor === s.id }" :aria-label="tr('试运行')" @click="openTrial(s)"><Icon name="play" :size="18" /></button>
            <button class="round sm" :aria-label="tr('编辑')" @click="edit(s)"><Icon name="edit" :size="18" /></button>
            <button class="round sm" :class="{ warn: confirmDel === s.id }" :aria-label="confirmDel === s.id ? tr('再点一次确认删除') : t('delete')" @click="remove(s.id)"><Icon name="trash" :size="18" /></button></div>
          </div>
          <div v-for="w in s.warnings" :key="w" class="warnbox wb">{{ w }}</div>
          <div v-if="trialFor === s.id" class="form trial">
            <label>{{ tr('试运行输入') }}<textarea v-model="trialInput" class="field plain" rows="2" :placeholder="tr('给技能一段示例输入，比如：今天的科技新闻')" /></label>
            <div class="acts"><span class="hintline">{{ tr('按实际用量扣额度，结果不保存。') }}</span><button class="btn pri" :disabled="trialBusy" @click="runTrial(s.id)">{{ trialBusy ? tr('运行中…') : tr('试运行') }}</button></div>
            <div v-if="trialRes" class="out">
              <div class="meta">{{ trialRes.model }} {{ tr('· 输入') }} {{ trialRes.input_tokens }} {{ tr('/ 输出') }} {{ trialRes.output_tokens }} {{ tr('token · 扣') }} {{ trialRes.charged }}<template v-if="trialRes.script_runs">{{ ' ' }}{{ tr('· 脚本运行') }} {{ trialRes.script_runs }} {{ tr('次') }}</template></div>
              <div class="md" v-html="renderMarkdown(trialRes.text)" />
            </div>
          </div>
          <div v-if="editing === s.id" class="form">
            <label>{{ tr('名称') }}<input v-model="ed.name" class="field" maxlength="64"></label>
            <label>{{ tr('简介') }}<input v-model="ed.description" class="field" maxlength="500"></label>
            <label>{{ tr('正文') }}<textarea v-model="ed.body" class="field" rows="10" /></label>
            <div class="acts"><button class="btn sec" @click="editing = null">{{ t('cancel') }}</button><button class="btn pri" @click="saveEdit(s.id)">{{ t('save') }}</button></div>
          </div>
        </div>
        <p v-if="!list.length" class="empty">{{ tr('还没有技能') }}</p>
      </div>
    </div></div>
  </div>
</template>

<style scoped>
.round.sm { color:var(--text-2); }
.round.sm.warn { color:var(--danger); }
.sk { border-top:1px solid var(--line); }
.sk:first-child { border-top:0; }
.sk .item { border-top:0; }
.cls { width:36px; height:36px; border-radius:10px; display:grid; place-items:center; font-weight:700; flex:none; background:var(--accent-soft); color:var(--accent); }
.cls.cB { background:var(--warn-bg); color:var(--warn); }
.cls.cC { background:var(--pay-split-bg); color:var(--pay-split); }
.wb { margin:0 14px 12px; }
.file { flex-direction:row !important; align-items:center; gap:8px !important; height:44px; padding:0 14px; border:1.5px dashed var(--line); border-radius:12px; cursor:pointer; color:var(--text-2) !important; font-size:14px !important; }
.round.sm.on { background:var(--accent-soft); color:var(--accent); }
.trial .out { background:var(--raise); border-radius:12px; padding:12px; font-size:14px; overflow-wrap:anywhere; }
.trial .md :deep(ul), .trial .md :deep(ol) { padding-left:20px; margin:0 0 6px; }
.trial .md :deep(p) { margin:0 0 6px; }
.trial .meta { font-size:12px; color:var(--text-3); margin-bottom:6px; }
.trial .acts { align-items:center; gap:10px; }
.trial .acts .hintline { flex:1 1 160px; margin:0; }
textarea.field.plain { font-family:inherit; font-size:14px; }
textarea.field { font-family:ui-monospace,Menlo,monospace; font-size:13px; }
</style>
