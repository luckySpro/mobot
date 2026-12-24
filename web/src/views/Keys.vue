<script setup lang="ts">
import { tr } from '../i18n'
import { computed, onMounted, reactive, ref } from 'vue'
import Icon from '../components/Icon.vue'
import { del, get, post, put, HttpError } from '../api'
import { session, toast } from '../session'
import { useConfirm } from '../confirm'

const { armed, confirmed } = useConfirm()
import type { OwnKey } from '../api/types/OwnKey'
import type { Provider } from '../api/types/Provider'
import type { ProviderKind } from '../api/types/ProviderKind'
import type { ProbeResult } from '../api/types/ProbeResult'
import type { ModelEntry } from '../api/types/ModelEntry'

const isAdmin = computed(() => session.user?.role === 'admin')
const defaults: Record<ProviderKind, string> = { openai: 'https://api.openai.com/v1', anthropic: 'https://api.anthropic.com' }
const kindName: Record<ProviderKind, string> = { openai: tr('OpenAI 兼容'), anthropic: 'Anthropic' }

function msg(e: unknown) {
  if (e instanceof HttpError) return e.body.details?.map((d) => d.message).join('；') || e.message
  return tr('操作失败')
}
function probeText(r: ProbeResult) {
  return `${r.ok ? '✓' : '✗'} ${r.message}（${r.latency_ms} ms）`
}

// ---------- 自有 Key ----------
const own = ref<OwnKey | null>(null)
const ownForm = reactive({ kind: 'openai' as ProviderKind, base_url: defaults.openai, model: '', enabled: true, api_key: '' })
const ownErr = ref('')
const ownProbe = ref('')
const ownBusy = ref(false)
const ownOpen = ref(false)

async function loadOwn() {
  own.value = await get<OwnKey | null>('/me/key')
  if (own.value) Object.assign(ownForm, { kind: own.value.kind, base_url: own.value.base_url, model: own.value.model, enabled: own.value.enabled, api_key: '' })
}
function ownKind(k: ProviderKind) {
  if (Object.values(defaults).includes(ownForm.base_url) || !ownForm.base_url) ownForm.base_url = defaults[k]
  ownForm.kind = k
}
async function saveOwn() {
  ownErr.value = ''
  ownBusy.value = true
  try {
    own.value = await put<OwnKey>('/me/key', { ...ownForm, api_key: ownForm.api_key.trim() || null })
    ownForm.api_key = ''
    ownOpen.value = false
    toast(tr('已保存，之后的对话会用你自己的 Key'))
  } catch (e) {
    ownErr.value = msg(e)
  } finally {
    ownBusy.value = false
  }
}
async function probeOwn() {
  ownProbe.value = tr('正在测试…')
  try {
    ownProbe.value = probeText(await post<ProbeResult>('/me/key/probe'))
  } catch (e) {
    ownProbe.value = msg(e)
  }
}
async function removeOwn() {
  if (!confirmed('own')) return
  try {
    await del('/me/key')
  } catch (e) {
    return toast(msg(e))
  }
  own.value = null
  ownForm.api_key = ''
  toast(tr('已删除，之后的对话改用平台额度'))
}

// ---------- 平台厂商与模型（管理员） ----------
const providers = ref<Provider[]>([])
const pForm = reactive({ id: 0, name: '', kind: 'openai' as ProviderKind, base_url: defaults.openai, api_key: '', enabled: true })
const pOpen = ref(false)
const pErr = ref('')
const mForm = reactive({ id: 0, provider_id: 0, model: '', label: '', multiplier: '1', enabled: true, is_default: false })
const mOpen = ref<number | null>(null)
const mErr = ref('')
const probes = reactive<Record<number, string>>({})

async function loadProviders() {
  if (isAdmin.value) providers.value = await get<Provider[]>('/admin/providers')
}
function editProvider(p?: Provider) {
  pErr.value = ''
  pOpen.value = true
  if (p) Object.assign(pForm, { id: p.id, name: p.name, kind: p.kind, base_url: p.base_url, api_key: '', enabled: p.enabled })
  else Object.assign(pForm, { id: 0, name: '', kind: 'openai', base_url: defaults.openai, api_key: '', enabled: true })
}
async function saveProvider() {
  pErr.value = ''
  const body = { name: pForm.name, kind: pForm.kind, base_url: pForm.base_url, enabled: pForm.enabled, api_key: pForm.api_key.trim() || null }
  try {
    if (pForm.id) await put(`/admin/providers/${pForm.id}`, body)
    else await post('/admin/providers', body)
    pOpen.value = false
    toast(tr('厂商已保存'))
    await loadProviders()
  } catch (e) {
    pErr.value = msg(e)
  }
}
async function removeProvider(p: Provider) {
  if (!confirmed(`p${p.id}`)) return
  try {
    await del(`/admin/providers/${p.id}`)
    toast(tr('已删除 {0}', p.name))
    await loadProviders()
  } catch (e) {
    toast(msg(e))
  }
}
function editModel(p: Provider, m?: ModelEntry) {
  mErr.value = ''
  mOpen.value = m ? m.id : -p.id
  if (m) Object.assign(mForm, { id: m.id, provider_id: p.id, model: m.model, label: m.label, multiplier: m.multiplier, enabled: m.enabled, is_default: m.is_default })
  else Object.assign(mForm, { id: 0, provider_id: p.id, model: '', label: '', multiplier: '1', enabled: true, is_default: !providers.value.some((x) => x.models.length) })
}
async function saveModel() {
  mErr.value = ''
  const body = { provider_id: mForm.provider_id, model: mForm.model, label: mForm.label, multiplier: mForm.multiplier, enabled: mForm.enabled, is_default: mForm.is_default }
  try {
    if (mForm.id) await put(`/admin/models/${mForm.id}`, body)
    else await post('/admin/models', body)
    mOpen.value = null
    toast(tr('模型已保存'))
    await loadProviders()
  } catch (e) {
    mErr.value = msg(e)
  }
}
async function removeModel(m: ModelEntry) {
  if (!confirmed(`m${m.id}`)) return
  try {
    await del(`/admin/models/${m.id}`)
    await loadProviders()
  } catch (e) {
    toast(msg(e))
  }
}
async function probeModel(m: ModelEntry) {
  probes[m.id] = tr('正在测试…')
  try {
    probes[m.id] = probeText(await post<ProbeResult>(`/admin/models/${m.id}/probe`))
  } catch (e) {
    probes[m.id] = msg(e)
  }
}
function pKind(k: ProviderKind) {
  if (Object.values(defaults).includes(pForm.base_url) || !pForm.base_url) pForm.base_url = defaults[k]
  pForm.kind = k
}

onMounted(() => {
  loadOwn().catch((e) => toast(msg(e)))
  loadProviders().catch((e) => toast(msg(e)))
})
</script>

<template>
  <div class="page">
    <div class="chead">
      <RouterLink :to="{ name: 'home' }" class="round sm back" :aria-label="tr('返回')"><Icon name="back" /></RouterLink>
      <div class="t"><div class="n">{{ tr('模型与密钥') }}</div><div class="s">{{ isAdmin ? tr('平台模型由你维护；也可以填写自己的 Key') : tr('可以填写自己的 Key，不占用平台额度') }}</div></div>
    </div>
    <div class="pbody"><div class="in">
      <!-- 自有 Key -->
      <div class="gtitle">{{ tr('我的 Key') }}</div>
      <div class="group">
        <div v-if="own && !ownOpen" class="item">
          <Icon name="key" />
          <div class="l">
            <div class="k">{{ kindName[own.kind] }} · {{ own.model }} <span class="tag" :class="{ off: !own.enabled }">{{ own.enabled ? tr('使用中') : tr('已停用') }}</span></div>
            <div class="d">{{ own.base_url }} {{ tr('· Key 末四位') }} {{ own.key_hint }}</div>
            <div v-if="ownProbe" class="d probe">{{ ownProbe }}</div>
          </div>
        </div>
        <div v-if="own && !ownOpen" class="acts pad">
          <button class="btn sec" @click="probeOwn">{{ tr('测试连接') }}</button>
          <button class="btn sec" @click="ownOpen = true">{{ tr('修改') }}</button>
          <span class="sp" />
          <button class="btn danger" @click="removeOwn">{{ armed === 'own' ? tr('确认删除') : tr('删除') }}</button>
        </div>
        <div v-if="!own && !ownOpen" class="item">
          <div class="l"><div class="k">{{ tr('还没有填写') }}</div><div class="d">{{ tr('填写后，对话会走你自己的 Key，只记录用量，默认不扣平台额度。') }}</div></div>
          <button class="btn pri" @click="ownOpen = true">{{ tr('填写') }}</button>
        </div>
        <form v-if="ownOpen" class="pad form" @submit.prevent="saveOwn">
          <div class="seg2"><button v-for="k in (['openai', 'anthropic'] as ProviderKind[])" :key="k" type="button" :class="{ on: ownForm.kind === k }" @click="ownKind(k)">{{ kindName[k] }}</button></div>
          <label>{{ tr('接口地址') }}<input v-model="ownForm.base_url" class="field" placeholder="https://…" autocomplete="off"></label>
          <label>{{ tr('模型名') }}<input v-model="ownForm.model" class="field" :placeholder="ownForm.kind === 'openai' ? tr('如 gpt-4.1-mini、deepseek-chat') : tr('如 claude-sonnet-4-5')" autocomplete="off" autocapitalize="off"></label>
          <label>API Key<input v-model="ownForm.api_key" class="field" type="password" :placeholder="own ? tr('留空沿用已保存的 Key') : 'sk-…'" autocomplete="off"></label>
          <label class="chk"><input v-model="ownForm.enabled" type="checkbox"> {{ tr('对话时使用这个 Key') }}</label>
          <p v-if="ownErr" class="err">{{ ownErr }}</p>
          <div class="acts"><button type="button" class="btn sec" @click="ownOpen = false">{{ tr('取消') }}</button><button class="btn pri" :disabled="ownBusy">{{ tr('保存') }}</button></div>
          <p class="muted tip">{{ tr('OpenAI 兼容包括 DeepSeek、通义千问、Kimi、OpenRouter 等。Key 加密保存，只有调用模型时才解密。') }}</p>
        </form>
      </div>

      <!-- 平台模型（管理员） -->
      <template v-if="isAdmin">
        <div class="gtitle row"><span>{{ tr('平台模型') }}</span><button class="link" @click="editProvider()">{{ tr('＋ 添加厂商') }}</button></div>
        <form v-if="pOpen" class="group pad form" @submit.prevent="saveProvider">
          <div class="seg2"><button v-for="k in (['openai', 'anthropic'] as ProviderKind[])" :key="k" type="button" :class="{ on: pForm.kind === k }" @click="pKind(k)">{{ kindName[k] }}</button></div>
          <label>{{ tr('名称') }}<input v-model="pForm.name" class="field" :placeholder="tr('如 OpenAI、DeepSeek')"></label>
          <label>{{ tr('接口地址') }}<input v-model="pForm.base_url" class="field" autocomplete="off"></label>
          <label>API Key<input v-model="pForm.api_key" class="field" type="password" :placeholder="pForm.id ? tr('留空不修改') : 'sk-…'" autocomplete="off"></label>
          <label class="chk"><input v-model="pForm.enabled" type="checkbox"> {{ tr('启用') }}</label>
          <p v-if="pErr" class="err">{{ pErr }}</p>
          <div class="acts"><button type="button" class="btn sec" @click="pOpen = false">{{ tr('取消') }}</button><button class="btn pri">{{ tr('保存') }}</button></div>
        </form>
        <p v-if="!providers.length && !pOpen" class="group empty">{{ tr('还没有配置平台模型。添加一个厂商和模型后，所有用户就能用平台额度对话了。') }}</p>
        <div v-for="p in providers" :key="p.id" class="group">
          <div class="item">
            <div class="l">
              <div class="k">{{ p.name }} <span class="tag">{{ kindName[p.kind] }}</span> <span v-if="!p.enabled" class="tag off">{{ tr('已停用') }}</span> <span v-if="!p.has_key" class="tag off">{{ tr('未填 Key') }}</span></div>
              <div class="d">{{ p.base_url }}</div>
            </div>
            <button class="btn sec" @click="editProvider(p)">{{ tr('编辑') }}</button>
          </div>
          <template v-for="m in p.models" :key="m.id">
            <div class="item sub">
              <div class="l">
                <div class="k">{{ m.label }} <span v-if="m.is_default" class="tag def">{{ tr('默认') }}</span> <span v-if="!m.enabled" class="tag off">{{ tr('已停用') }}</span></div>
                <div class="d">{{ m.model }} {{ tr('· 倍率 ×') }}{{ m.multiplier }}</div>
                <div v-if="probes[m.id]" class="d probe">{{ probes[m.id] }}</div>
              </div>
              <div class="ib"><button class="btn sec" @click="probeModel(m)">{{ tr('测试') }}</button>
              <button class="btn sec" @click="editModel(p, m)">{{ tr('编辑') }}</button></div>
            </div>
            <form v-if="mOpen === m.id" class="pad form sub" @submit.prevent="saveModel">
              <div class="grid2">
                <label>{{ tr('模型名') }}<input v-model="mForm.model" class="field"></label>
                <label>{{ tr('显示名') }}<input v-model="mForm.label" class="field"></label>
                <label>{{ tr('扣减倍率') }}<input v-model="mForm.multiplier" class="field" inputmode="decimal"></label>
              </div>
              <label class="chk"><input v-model="mForm.enabled" type="checkbox"> {{ tr('启用') }}</label>
              <label class="chk"><input v-model="mForm.is_default" type="checkbox"> {{ tr('设为默认模型') }}</label>
              <p v-if="mErr" class="err">{{ mErr }}</p>
              <div class="acts"><button type="button" class="btn danger" @click="removeModel(m)">{{ armed === `m${m.id}` ? tr('确认删除') : tr('删除') }}</button><span class="sp" /><button type="button" class="btn sec" @click="mOpen = null">{{ tr('取消') }}</button><button class="btn pri">{{ tr('保存') }}</button></div>
            </form>
          </template>
          <form v-if="mOpen === -p.id" class="pad form sub" @submit.prevent="saveModel">
            <div class="grid2">
              <label>{{ tr('模型名') }}<input v-model="mForm.model" class="field" :placeholder="tr('厂商的模型 ID')" autocapitalize="off"></label>
              <label>{{ tr('显示名') }}<input v-model="mForm.label" class="field" :placeholder="tr('可选')"></label>
              <label>{{ tr('扣减倍率') }}<input v-model="mForm.multiplier" class="field" inputmode="decimal" placeholder="1"></label>
            </div>
            <label class="chk"><input v-model="mForm.is_default" type="checkbox"> {{ tr('设为默认模型') }}</label>
            <p v-if="mErr" class="err">{{ mErr }}</p>
            <div class="acts"><button type="button" class="btn sec" @click="mOpen = null">{{ tr('取消') }}</button><button class="btn pri">{{ tr('添加') }}</button></div>
          </form>
          <div class="acts pad foot">
            <button class="link" @click="editModel(p)">{{ tr('＋ 添加模型') }}</button>
            <span class="sp" />
            <button v-if="!p.models.length" class="link danger" @click="removeProvider(p)">{{ armed === `p${p.id}` ? tr('确认删除') : tr('删除厂商') }}</button>
          </div>
        </div>
        <p class="muted tip">{{ tr('扣减倍率：一次调用扣减 =（输入 + 输出 token）× 倍率。贵的模型可以设大于 1。') }}</p>
      </template>
    </div></div>
  </div>
</template>

<style scoped>
.round.sm { color:var(--text-2); }
.pad { padding:14px; }
.form { display:flex; flex-direction:column; gap:12px; }
label { display:flex; flex-direction:column; gap:6px; font-size:13px; color:var(--text-3); }
.field { color:var(--text); }
.chk { flex-direction:row; align-items:center; gap:8px; color:var(--text-2); font-size:14px; }
.chk input { flex:none; width:18px; height:18px; accent-color:var(--accent); }
.acts { display:flex; gap:8px; align-items:center; flex-wrap:wrap; }
.acts .sp { flex:1; }
.acts.pad { padding-top:0; }
.acts.foot { padding-top:10px; border-top:1px solid var(--line); }
.seg2 { display:flex; gap:6px; }
.seg2 button { padding:7px 14px; border-radius:14px; background:var(--raise); color:var(--text-2); font-size:14px; }
.seg2 button.on { background:var(--accent); color:var(--on-accent); font-weight:600; }
.grid2 { display:grid; grid-template-columns:repeat(3,minmax(0,1fr)); gap:10px; }
@media (max-width:560px) { .grid2 { grid-template-columns:minmax(0,1fr); } }
.gtitle.row { display:flex; justify-content:space-between; align-items:center; margin-top:18px; }
.link { color:var(--accent); font-size:13px; font-weight:600; }
.link.danger { color:var(--danger); }
.tag.off { color:var(--warn); border-color:var(--warn); }
.tag.def { color:var(--accent); border-color:var(--accent); }
.sub { background:color-mix(in srgb, var(--raise) 50%, transparent); }
.item.sub { padding-left:22px; }
.probe { color:var(--text-2); margin-top:2px; }
.tip { font-size:12px; margin:4px 4px 0; }
.group.empty { padding:24px 16px; }
</style>
