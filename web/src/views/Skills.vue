<script setup lang="ts">
import { onMounted, reactive, ref } from 'vue'
import Icon from '../components/Icon.vue'
import { del, get, post, put } from '../api'
import { errText, relTime } from '../store'
import { toast } from '../session'
import { t } from '../i18n'
import type { Skill } from '../api/types/Skill'

const list = ref<Skill[] | null>(null)
const mode = ref<'paste' | 'git' | 'zip'>('paste')
const text = ref('')
const url = ref('')
const zipFile = ref<File | null>(null)
const busy = ref(false)
const err = ref('')
const editing = ref<number | null>(null)
const ed = reactive({ name: '', description: '', body: '' })
const confirmDel = ref<number | null>(null)

const classText: Record<string, string> = { A: '纯提示词', B: '带脚本', C: '需外部服务' }

async function load() {
  list.value = await get<Skill[]>('/skills')
}
onMounted(() => load().catch(() => toast('加载失败')))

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
      if (!zipFile.value) throw new Error('请选择 zip 文件')
      if (zipFile.value.size > 3 * 1024 * 1024) throw new Error('zip 太大（超过 3 MB）')
      body = { source: 'zip', name: zipFile.value.name, data: await toBase64(zipFile.value) }
    }
    const s = await post<Skill>('/skills', body)
    text.value = ''
    url.value = ''
    zipFile.value = null
    await load()
    toast(`已导入“${s.name}”`)
  } catch (e) {
    err.value = errText(e, '导入失败')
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
    toast('已保存')
  } catch (e) {
    toast(errText(e, '保存失败'))
  }
}
async function remove(id: number) {
  if (confirmDel.value !== id) {
    confirmDel.value = id
    setTimeout(() => (confirmDel.value = null), 3000)
    return
  }
  await del(`/skills/${id}`)
  await load()
  toast('已删除')
}
</script>

<template>
  <div class="page">
    <div class="chead">
      <RouterLink :to="{ name: 'home' }" class="round sm back" :aria-label="t('back')"><Icon name="back" /></RouterLink>
      <div class="t"><div class="n">{{ t('skills') }}</div><div class="s">导入 SKILL.md，在对话里输入“/技能名”或在定时任务里选用</div></div>
    </div>
    <div class="pbody"><div class="in">
      <div class="group form">
        <div class="seg">
          <button :class="{ on: mode === 'paste' }" @click="mode = 'paste'">粘贴</button>
          <button :class="{ on: mode === 'git' }" @click="mode = 'git'">GitHub</button>
          <button :class="{ on: mode === 'zip' }" @click="mode = 'zip'">zip 包</button>
        </div>
        <textarea v-if="mode === 'paste'" v-model="text" class="field" rows="6" placeholder="---&#10;name: daily-brief&#10;description: 用三点概括&#10;---&#10;正文：告诉模型怎么做" />
        <input v-else-if="mode === 'git'" v-model="url" class="field" placeholder="https://github.com/用户/仓库/tree/main/skills/xxx">
        <label v-else class="file"><Icon name="upload" :size="18" />{{ zipFile ? zipFile.name : '选择 zip 文件（最大 3 MB）' }}<input type="file" accept=".zip,application/zip" hidden @change="onFile"></label>
        <p class="hintline">只读取 SKILL.md 的说明交给模型；技能里的脚本当前版本不会执行。</p>
        <p v-if="err" class="err">{{ err }}</p>
        <div class="acts"><button class="btn pri" :disabled="busy" @click="doImport">导入</button></div>
      </div>

      <div class="gtitle">我的技能</div>
      <p v-if="!list" class="empty">加载中…</p>
      <div v-else class="group">
        <div v-for="s in list" :key="s.id" class="sk">
          <div class="item">
            <span class="cls" :class="'c' + s.class">{{ s.class }}</span>
            <div class="l">
              <div class="k">/{{ s.name }} <span class="tag">{{ classText[s.class] }}</span></div>
              <div class="d">{{ s.description || '没有简介' }} · {{ s.source === 'git' ? 'GitHub' : s.source === 'zip' ? 'zip' : '粘贴' }} · {{ relTime(s.updated_at) }}</div>
            </div>
            <button class="round sm" aria-label="编辑" @click="edit(s)"><Icon name="edit" :size="18" /></button>
            <button class="round sm" :class="{ warn: confirmDel === s.id }" :aria-label="confirmDel === s.id ? '再点一次确认删除' : t('delete')" @click="remove(s.id)"><Icon name="trash" :size="18" /></button>
          </div>
          <div v-for="w in s.warnings" :key="w" class="warnbox wb">{{ w }}</div>
          <div v-if="editing === s.id" class="form">
            <label>名称<input v-model="ed.name" class="field" maxlength="64"></label>
            <label>简介<input v-model="ed.description" class="field" maxlength="500"></label>
            <label>正文<textarea v-model="ed.body" class="field" rows="10" /></label>
            <div class="acts"><button class="btn sec" @click="editing = null">{{ t('cancel') }}</button><button class="btn pri" @click="saveEdit(s.id)">{{ t('save') }}</button></div>
          </div>
        </div>
        <p v-if="!list.length" class="empty">还没有技能</p>
      </div>
    </div></div>
  </div>
</template>

<style scoped>
.round.sm { color:var(--text-2); }
.round.sm.warn { background:var(--danger-bg); color:var(--danger); }
.sk { border-top:1px solid var(--line); }
.sk:first-child { border-top:0; }
.sk .item { border-top:0; }
.cls { width:36px; height:36px; border-radius:10px; display:grid; place-items:center; font-weight:700; flex:none; background:var(--accent-soft); color:var(--accent); }
.cls.cB { background:var(--warn-bg); color:var(--warn); }
.cls.cC { background:var(--pay-split-bg); color:var(--pay-split); }
.wb { margin:0 14px 12px; }
.file { flex-direction:row !important; align-items:center; gap:8px !important; height:44px; padding:0 14px; border:1.5px dashed var(--line); border-radius:12px; cursor:pointer; color:var(--text-2) !important; font-size:14px !important; }
textarea.field { font-family:ui-monospace,Menlo,monospace; font-size:13px; }
</style>
