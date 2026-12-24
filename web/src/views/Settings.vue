<script setup lang="ts">
import { i18n, tr } from '../i18n'
import { computed, onMounted, reactive, ref } from 'vue'
import Icon from '../components/Icon.vue'
import { get, put, post, HttpError } from '../api'
import { fmtTime, toast } from '../session'
import type { SettingCategory } from '../api/types/SettingCategory'
import type { I18nText } from '../api/types/I18nText'
import type { SettingItem } from '../api/types/SettingItem'
import type { SettingAuditEntry } from '../api/types/SettingAuditEntry'
import type { SettingsExport } from '../api/types/SettingsExport'

/** 配置项名称与说明由服务端给出四种语言。 */
const L = (x: I18nText) => ({ 'zh-CN': x.zh_hans, 'zh-TW': x.zh_hant, en: x.en, ja: x.ja })[i18n.lang] || x.zh_hans
const MASK = '********'
const cats = ref<SettingCategory[]>([])
const active = ref('quota')
const loading = ref(true)
const loadError = ref('')
const saving = ref(false)
// 草稿：键 → 输入框里的字符串或布尔；null 表示恢复默认。
const draft = reactive<Record<string, string | boolean | null>>({})
const errors = reactive<Record<string, string>>({})
const audit = ref<SettingAuditEntry[]>([])
const query = ref('')

const all = computed(() => cats.value.flatMap((c) => c.items))
const byKey = computed(() => Object.fromEntries(all.value.map((i) => [i.key, i])))
const shown = computed<SettingItem[]>(() => {
  const q = query.value.trim().toLowerCase()
  if (q) return all.value.filter((i) => L(i.label).toLowerCase().includes(q) || i.key.includes(q) || L(i.help).toLowerCase().includes(q))
  return cats.value.find((c) => c.key === active.value)?.items ?? []
})
const dirtyKeys = computed(() => Object.keys(draft))

type Kind = { type: string; min?: number; max?: number; unit?: string | null; format?: string; max_len?: number }
const kindOf = (i: SettingItem) => i.kind as unknown as Kind

function display(i: SettingItem): string | boolean {
  if (i.key in draft) {
    const d = draft[i.key]
    return d === null ? display({ ...i, value: i.default }) : d
  }
  const k = kindOf(i)
  if (k.type === 'bool') return Boolean(i.value)
  if (k.type === 'secret') return ''
  return i.value == null ? '' : String(i.value)
}

function edit(i: SettingItem, v: string | boolean) {
  delete errors[i.key]
  const k = kindOf(i)
  const cur = k.type === 'bool' ? Boolean(i.value) : k.type === 'secret' ? '' : String(i.value ?? '')
  if (v === cur) delete draft[i.key]
  else draft[i.key] = v
}

function resetDefault(i: SettingItem) {
  delete errors[i.key]
  if (i.is_default) delete draft[i.key]
  else draft[i.key] = null
}

function onReset(i: SettingItem) {
  // 已有草稿：先撤销草稿；否则改为恢复默认。
  if (i.key in draft && draft[i.key] !== null) {
    delete draft[i.key]
    delete errors[i.key]
  } else resetDefault(i)
}

function unitText(i: SettingItem) {
  const k = kindOf(i)
  if (k.type === 'percent') return '%'
  return k.unit ?? ''
}

function fmtValue(v: unknown, key: string): string {
  if (v === null || v === undefined) return tr('默认值')
  const i = byKey.value[key]
  if (typeof v === 'boolean') return v ? tr('开') : tr('关')
  if (typeof v === 'number') {
    const u = i ? unitText(i) : ''
    return v.toLocaleString('en-US') + (u === '%' ? '%' : u ? ` ${u}` : '')
  }
  if (v === '') return tr('（空）')
  return String(v)
}

function toValue(i: SettingItem, d: string | boolean | null): { ok: true; v: unknown } | { ok: false; msg: string } {
  if (d === null) return { ok: true, v: null }
  const k = kindOf(i)
  if (k.type === 'bool') return { ok: true, v: d }
  const s = String(d).trim()
  if (k.type === 'integer' || k.type === 'percent') {
    const n = Number(s.replace(/[,，\s]/g, ''))
    if (!s || !Number.isInteger(n)) return { ok: false, msg: tr('请输入整数') }
    return { ok: true, v: n }
  }
  if (k.type === 'secret' && s === '') return { ok: false, msg: tr('留空表示不修改，若要清除请点“恢复默认”') }
  return { ok: true, v: s }
}

async function load() {
  loading.value = true
  loadError.value = ''
  try {
    cats.value = await get<SettingCategory[]>('/admin/settings')
    audit.value = await get<SettingAuditEntry[]>('/admin/settings/audit?limit=30')
  } catch (e) {
    loadError.value = e instanceof HttpError ? e.message : tr('加载失败')
  } finally {
    loading.value = false
  }
}

async function save() {
  const changes: { key: string; value: unknown }[] = []
  for (const key of dirtyKeys.value) {
    const r = toValue(byKey.value[key], draft[key])
    if (!r.ok) errors[key] = r.msg
    else changes.push({ key, value: r.v })
  }
  if (Object.keys(errors).length) return
  saving.value = true
  try {
    await put('/admin/settings', { changes })
    for (const k of Object.keys(draft)) delete draft[k]
    toast(tr('已保存 {0} 项，立即生效', changes.length))
    await load()
  } catch (e) {
    if (e instanceof HttpError && e.body.details?.length) {
      for (const d of e.body.details) errors[d.field] = d.message
    } else toast(e instanceof HttpError ? e.message : tr('保存失败'))
  } finally {
    saving.value = false
  }
}

function discard() {
  for (const k of Object.keys(draft)) delete draft[k]
  for (const k of Object.keys(errors)) delete errors[k]
}

async function rollback(a: SettingAuditEntry) {
  try {
    await post(`/admin/settings/audit/${a.id}/rollback`)
    toast(tr('已把“{0}”回滚到 {1}', byKey.value[a.key] ? L(byKey.value[a.key].label) : a.key, fmtValue(a.old_value, a.key)))
    await load()
  } catch (e) {
    toast(e instanceof HttpError ? e.message : tr('回滚失败'))
  }
}

async function exportAll() {
  const data = await get<SettingsExport>('/admin/settings/export').catch((e) => void toast(e instanceof HttpError ? e.message : tr('加载失败')))
  if (!data) return
  const blob = new Blob([JSON.stringify(data, null, 2)], { type: 'application/json' })
  const a = document.createElement('a')
  a.href = URL.createObjectURL(blob)
  a.download = `mobot-settings-${new Date().toISOString().slice(0, 10)}.json`
  a.click()
  URL.revokeObjectURL(a.href)
}

const fileInput = ref<HTMLInputElement>()
async function importFile(ev: Event) {
  const f = (ev.target as HTMLInputElement).files?.[0]
  if (!f) return
  try {
    const body = JSON.parse(await f.text())
    const r = await put<{ changed: number }>('/admin/settings/import', body)
    toast(tr('导入完成，更新了 {0} 项', r.changed))
    await load()
  } catch (e) {
    toast(e instanceof HttpError ? e.message : tr('文件格式不对，请选择从这里导出的 JSON'))
  } finally {
    if (fileInput.value) fileInput.value.value = ''
  }
}

const auditShown = computed(() => {
  if (query.value.trim()) return audit.value.slice(0, 10)
  const keys = new Set(shown.value.map((i) => i.key))
  return audit.value.filter((a) => keys.has(a.key)).slice(0, 10)
})

onMounted(load)
</script>

<template>
  <div class="page">
    <div class="chead">
      <RouterLink :to="{ name: 'home' }" class="round sm back" :aria-label="tr('返回')"><Icon name="back" /></RouterLink>
      <div class="t"><div class="n">{{ tr('设置中心') }}</div><div class="s">{{ tr('所有业务配置在这里改，保存后立即生效') }}</div></div>
      <button class="round sm" :title="tr('导出配置')" :aria-label="tr('导出配置')" @click="exportAll"><Icon name="download" /></button>
      <button class="round sm" :title="tr('导入配置')" :aria-label="tr('导入配置')" @click="fileInput?.click()"><Icon name="upload" /></button>
      <input ref="fileInput" type="file" accept="application/json,.json" hidden @change="importFile">
    </div>
    <div class="pbody"><div class="in">
      <div class="sbox"><Icon name="search" :size="18" /><input v-model="query" :placeholder="tr('搜索配置项')" :aria-label="tr('搜索配置项')"></div>
      <div v-if="!query" class="tabs" role="tablist">
        <button v-for="c in cats" :key="c.key" role="tab" :aria-selected="active === c.key" :class="{ on: active === c.key }" @click="active = c.key">
          {{ L(c.label) }}<span v-if="c.items.some((i) => i.key in draft)" class="dot" />
        </button>
      </div>
      <p v-if="loading" class="empty">{{ tr('加载中…') }}</p>
      <p v-else-if="loadError" class="empty">{{ loadError }} <button class="btn sec" @click="load">{{ tr('重试') }}</button></p>
      <template v-else>
        <div v-if="shown.length" class="group">
          <div v-for="i in shown" :key="i.key" class="item">
            <div class="l">
              <div class="k">{{ L(i.label) }} <span v-if="!i.is_default && !(i.key in draft)" class="tag">{{ tr('已修改') }}</span></div>
              <div class="d">{{ L(i.help) }}</div>
              <div class="d mono">{{ i.key }}<template v-if="i.updated_by"> · {{ i.updated_by }} {{ fmtTime(i.updated_at) }}</template></div>
              <div v-if="errors[i.key]" class="err">{{ errors[i.key] }}</div>
            </div>
            <div class="ctl">
              <button v-if="kindOf(i).type === 'bool'" role="switch" :aria-checked="display(i) === true" class="toggle" :class="{ on: display(i) === true, dirty: i.key in draft }" :aria-label="L(i.label)" @click="edit(i, !(display(i) === true))" />
              <label v-else class="input" :class="{ dirty: i.key in draft, bad: errors[i.key], wide: kindOf(i).type !== 'integer' && kindOf(i).type !== 'percent' }">
                <input
                  :type="kindOf(i).type === 'secret' ? 'password' : 'text'"
                  :inputmode="kindOf(i).type === 'integer' || kindOf(i).type === 'percent' ? 'numeric' : 'text'"
                  :placeholder="kindOf(i).type === 'secret' ? (i.value === MASK ? tr('已设置，留空不修改') : tr('未设置')) : ''"
                  :value="display(i)" :aria-label="L(i.label)" autocomplete="off"
                  @input="edit(i, ($event.target as HTMLInputElement).value)"
                >
                <span v-if="unitText(i)" class="unit">{{ unitText(i) }}</span>
              </label>
              <button v-if="!i.is_default || i.key in draft" class="reset" :title="tr('恢复默认')" :aria-label="tr('{0}恢复默认', L(i.label))" @click="onReset(i)"><Icon name="undo" :size="18" /></button>
            </div>
          </div>
        </div>
        <p v-else class="empty">{{ query ? tr('没有匹配的配置项') : tr('这一类暂时没有配置项，会随后续功能加入') }}</p>
        <template v-if="auditShown.length">
          <div class="gtitle">{{ tr('最近变更') }}</div>
          <div class="group">
            <div v-for="a in auditShown" :key="a.id" class="item small">
              <div class="l">
                <div>{{ byKey[a.key] ? L(byKey[a.key].label) : a.key }} · {{ fmtValue(a.old_value, a.key) }} → {{ fmtValue(a.new_value, a.key) }} <span v-if="a.rollback_of" class="tag">{{ tr('回滚') }}</span></div>
                <div class="d">{{ a.actor }} · {{ fmtTime(a.created_at) }}</div>
              </div>
              <button v-if="!byKey[a.key]?.sensitive" class="link" @click="rollback(a)">{{ tr('回滚') }}</button>
            </div>
          </div>
        </template>
      </template>
    </div></div>
    <div v-if="dirtyKeys.length" class="savebar">
      <span>{{ dirtyKeys.length }} {{ tr('项未保存') }}</span>
      <button class="btn ghost" @click="discard">{{ tr('撤销') }}</button>
      <button class="btn pri" :disabled="saving" @click="save">{{ saving ? tr('保存中…') : tr('保存') }}</button>
    </div>
  </div>
</template>

<style scoped>
.page { position:relative; }
.round.sm { color:var(--text-2); }
.sbox { display:flex; align-items:center; gap:8px; height:40px; border-radius:20px; background:var(--raise); padding:0 14px; color:var(--text-3); }
.sbox input { flex:1; min-width:0; background:none; border:0; outline:none; color:var(--text); }
.tabs { display:flex; gap:8px; overflow-x:auto; padding:14px 0; scrollbar-width:none; }
.tabs button { flex:none; padding:7px 14px; border-radius:16px; background:var(--raise); color:var(--text-2); font-size:14px; position:relative; }
.tabs button.on { background:var(--accent); color:var(--on-accent); font-weight:600; }
.tabs .dot { position:absolute; top:4px; right:6px; width:6px; height:6px; border-radius:50%; background:var(--warn); }
.pbody .in { padding-top:14px; }
.group { margin-top:0; }
.tabs + .group, .tabs + p { margin-top:0; }
.sbox + .group { margin-top:14px; }
.mono { font-family:ui-monospace,Menlo,monospace; font-size:11px; }
.ctl { display:flex; align-items:center; gap:4px; flex:none; }
.input { display:flex; align-items:center; gap:4px; height:36px; border-radius:10px; background:var(--raise); padding:0 10px; border:1px solid transparent; width:130px; }
.input.wide { width:min(220px,42vw); }
.input input { flex:1; min-width:0; width:100%; background:none; border:0; outline:none; text-align:right; font-variant-numeric:tabular-nums; font-size:14px; color:var(--text); }
.input.wide input { text-align:left; }
.input .unit { font-size:12px; color:var(--text-3); }
.input:focus-within, .input.dirty { border-color:var(--accent); }
.input.bad { border-color:var(--danger); }
.toggle { width:44px; height:26px; border-radius:13px; background:var(--line); position:relative; flex:none; }
.toggle::after { content:""; position:absolute; top:3px; left:3px; width:20px; height:20px; border-radius:50%; background:var(--surface); transition:left .15s; }
.toggle.on { background:var(--accent); }
.toggle.on::after { left:21px; }
.toggle.dirty { outline:2px solid var(--accent); outline-offset:2px; }
.reset { width:30px; height:30px; display:grid; place-items:center; color:var(--text-3); border-radius:8px; }
.item.small { font-size:13px; }
.link { color:var(--accent); font-size:13px; font-weight:600; flex:none; }
.savebar { position:absolute; left:16px; right:16px; bottom:calc(18px + var(--sab)); max-width:760px; margin:0 auto; display:flex; align-items:center; gap:10px; background:var(--text); color:var(--bg); border-radius:18px; padding:10px 10px 10px 16px; }
.savebar span { flex:1; font-size:14px; }
.btn.ghost { color:var(--bg); }
@media (max-width:520px) { .item { flex-wrap:wrap; } .item .l { flex:1 1 180px; } .ctl { margin-left:auto; } }
</style>
