<script setup lang="ts">
import { onMounted, reactive, ref } from 'vue'
import Icon from '../components/Icon.vue'
import { del, get, post, put } from '../api'
import { errText, relTime } from '../store'
import { toast } from '../session'
import { t, tr } from '../i18n'
import { useConfirm } from '../confirm'
import type { SitePolicy } from '../api/types/SitePolicy'
import type { SandboxCheck } from '../api/types/SandboxCheck'

const list = ref<SitePolicy[] | null>(null)
const editing = ref<number | 'new' | null>(null)
const f = reactive({ domain: '', level: 'public', note: '' })
const err = ref('')
const { armed, confirmed } = useConfirm()
const check = ref<SandboxCheck | null>(null)
const checking = ref(false)

const levels: Record<string, { label: string; desc: string }> = {
  block: { label: tr('禁止'), desc: tr('任何任务都不能访问') },
  public: { label: tr('只读公开'), desc: tr('可以访问，但不带凭证') },
  auth: { label: tr('允许凭证'), desc: tr('可以访问，并按凭证规则带上用户的令牌') },
}

async function load() {
  list.value = await get<SitePolicy[]>('/admin/site-policies')
}
onMounted(() => load().catch(() => toast(tr('加载失败'))))

function open(p?: SitePolicy) {
  err.value = ''
  editing.value = p ? p.id : 'new'
  Object.assign(f, p ? { domain: p.domain, level: p.level, note: p.note } : { domain: '', level: 'public', note: '' })
}
async function save() {
  err.value = ''
  try {
    if (editing.value === 'new') await post('/admin/site-policies', f)
    else await put(`/admin/site-policies/${editing.value}`, f)
    editing.value = null
    await load()
    toast(tr('已保存，立即生效'))
  } catch (e) {
    err.value = errText(e, tr('保存失败'))
  }
}
async function remove(id: number) {
  if (!confirmed(id)) return
  try {
    await del(`/admin/site-policies/${id}`)
    await load()
    toast(tr('已删除'))
  } catch (e) {
    toast(errText(e))
  }
}
async function runCheck() {
  checking.value = true
  check.value = null
  try {
    check.value = await post<SandboxCheck>('/admin/sandbox/check')
  } catch (e) {
    check.value = { ok: false, message: errText(e, tr('自检失败')) }
  } finally {
    checking.value = false
  }
}
</script>

<template>
  <div class="page">
    <div class="chead">
      <RouterLink :to="{ name: 'home' }" class="round sm back" :aria-label="t('back')"><Icon name="back" /></RouterLink>
      <div class="t"><div class="n">{{ t('egress') }}</div><div class="s">{{ tr('控制任务能访问哪些网站，以及技能脚本的隔离运行') }}</div></div>
      <button class="btn pri" @click="open()"><Icon name="plus" :size="18" />{{ tr('添加站点') }}</button>
    </div>
    <div class="pbody"><div class="in">
      <div class="legend">
        <span v-for="(v, k) in levels" :key="k" class="lv" :class="k"><b>{{ v.label }}</b>{{ v.desc }}</span>
      </div>
      <p class="hintline">{{ tr('按域名后缀匹配，越具体的优先；没登记的站点按设置中心“出口 · 默认站点级别”处理。内网地址始终禁止。') }}</p>

      <form v-if="editing" class="group form" @submit.prevent="save">
        <div class="row">
          <label class="grow">{{ tr('域名') }}<input v-model="f.domain" class="field" :placeholder="tr('example.com（含子域名）')"></label>
          <label class="grow">{{ tr('级别') }}
            <select v-model="f.level" class="field">
              <option v-for="(v, k) in levels" :key="k" :value="k">{{ v.label }}</option>
            </select>
          </label>
        </div>
        <label>{{ tr('备注') }}<input v-model="f.note" class="field" maxlength="200" :placeholder="tr('可选，比如：公司内部 Wiki')"></label>
        <p v-if="err" class="err">{{ err }}</p>
        <div class="acts"><button type="button" class="btn sec" @click="editing = null">{{ t('cancel') }}</button><button class="btn pri">{{ t('save') }}</button></div>
      </form>

      <div class="gtitle">{{ tr('站点策略') }}</div>
      <p v-if="!list" class="empty">{{ tr('加载中…') }}</p>
      <div v-else class="group">
        <div v-for="p in list" :key="p.id" class="item">
          <span class="badge" :class="p.level">{{ levels[p.level]?.label ?? p.level }}</span>
          <div class="l"><div class="k">{{ p.domain }}</div><div class="d">{{ p.note || tr('没有备注') }} · {{ relTime(p.updated_at) }}</div></div>
          <div class="ib"><button class="round sm" :aria-label="tr('编辑')" @click="open(p)"><Icon name="edit" :size="18" /></button>
          <button class="round sm" :class="{ warn: armed === p.id }" :aria-label="armed === p.id ? tr('再点一次确认删除') : t('delete')" @click="remove(p.id)"><Icon name="trash" :size="18" /></button></div>
        </div>
        <p v-if="!list.length" class="empty">{{ tr('还没有站点策略，所有公开站点按默认级别处理。') }}</p>
      </div>

      <div class="gtitle">{{ tr('脚本沙箱') }}</div>
      <div class="group form">
        <p class="hintline">{{ tr('带脚本的技能（B 类）在 Docker + gVisor 容器里运行：不能联网、文件系统只读、限制内存和进程数。在设置中心“出口”里开启并设置镜像与限额，然后在这里自检。') }}</p>
        <div class="acts"><button class="btn pri" :disabled="checking" @click="runCheck"><Icon name="shield" :size="18" />{{ checking ? tr('自检中…') : tr('运行自检') }}</button></div>
        <div v-if="check" class="res" :class="{ ok: check.ok }">{{ check.ok ? tr('可用：') : tr('不可用：') }}{{ check.message }}</div>
      </div>
    </div></div>
  </div>
</template>

<style scoped>
.round.sm:not(.warn) { color:var(--text-2); }
.grow { flex:1 1 200px; }
.item .k { overflow-wrap:anywhere; }
.legend { display:flex; flex-wrap:wrap; gap:8px; margin-bottom:8px; }
.lv { font-size:12px; padding:6px 10px; border-radius:10px; background:var(--surface); border:1px solid var(--line); color:var(--text-3); }
.lv b { margin-right:6px; }
.lv.block b, .badge.block { color:var(--danger); }
.lv.public b, .badge.public { color:var(--warn); }
.lv.auth b, .badge.auth { color:var(--accent); }
.badge { height:auto; font-size:12px; padding:3px 8px; border-radius:999px; background:var(--raise); white-space:nowrap; font-weight:600; }
.badge.block { background:var(--danger-bg); }
.badge.public { background:var(--warn-bg); }
.badge.auth { background:var(--accent-soft); }
.hintline { margin-bottom:12px; }
.res { font-size:13px; padding:10px 12px; border-radius:10px; background:var(--danger-bg); color:var(--danger); overflow-wrap:anywhere; }
.res.ok { background:var(--accent-soft); color:var(--accent); }
</style>
