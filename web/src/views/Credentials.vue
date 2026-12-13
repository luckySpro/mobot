<script setup lang="ts">
import { onMounted, reactive, ref } from 'vue'
import Icon from '../components/Icon.vue'
import { del, get, post, put } from '../api'
import { errText, relTime } from '../store'
import { toast } from '../session'
import { t } from '../i18n'
import type { Credential } from '../api/types/Credential'
import type { EgressEntry } from '../api/types/EgressEntry'

const list = ref<Credential[]>([])
const log = ref<EgressEntry[]>([])
const editing = ref<number | 'new' | null>(null)
const f = reactive({ name: '', domain: '', header_name: 'Authorization', value: '' })
const err = ref('')

async function load() {
  ;[list.value, log.value] = await Promise.all([get<Credential[]>('/credentials'), get<EgressEntry[]>('/egress-log')])
}
onMounted(() => load().catch(() => toast('加载失败')))

function open(c?: Credential) {
  err.value = ''
  editing.value = c ? c.id : 'new'
  Object.assign(f, c ? { name: c.name, domain: c.domain, header_name: c.header_name, value: '' } : { name: '', domain: '', header_name: 'Authorization', value: '' })
}
async function save() {
  err.value = ''
  const body = { ...f, value: f.value ? f.value : editing.value === 'new' ? '' : null }
  try {
    if (editing.value === 'new') await post('/credentials', body)
    else await put(`/credentials/${editing.value}`, body)
    editing.value = null
    await load()
    toast('已保存')
  } catch (e) {
    err.value = errText(e, '保存失败')
  }
}
async function remove(id: number) {
  await del(`/credentials/${id}`)
  await load()
  toast('已删除')
}
</script>

<template>
  <div class="page">
    <div class="chead">
      <RouterLink :to="{ name: 'home' }" class="round sm back" :aria-label="t('back')"><Icon name="back" /></RouterLink>
      <div class="t"><div class="n">{{ t('credentials') }}</div><div class="s">任务联网时，服务端按域名自动带上你的凭证，模型看不到明文</div></div>
      <button class="btn pri" @click="open()"><Icon name="plus" :size="18" />添加</button>
    </div>
    <div class="pbody"><div class="in">
      <form v-if="editing" class="group form" @submit.prevent="save">
        <label>名称<input v-model="f.name" class="field" maxlength="40" placeholder="如 公司 Wiki"></label>
        <div class="row">
          <label class="grow">域名<input v-model="f.domain" class="field" placeholder="api.example.com（含子域名）"></label>
          <label class="grow">请求头<input v-model="f.header_name" class="field" placeholder="Authorization"></label>
        </div>
        <label>值<input v-model="f.value" class="field" type="password" autocomplete="off" :placeholder="editing === 'new' ? '如 Bearer xxxxx' : '留空保持不变'"></label>
        <p class="hintline">加密保存，界面只显示末几位。分享出去的共享运行不会使用你的凭证。</p>
        <p v-if="err" class="err">{{ err }}</p>
        <div class="acts"><button type="button" class="btn sec" @click="editing = null">{{ t('cancel') }}</button><button class="btn pri">{{ t('save') }}</button></div>
      </form>
      <div class="group">
        <div v-for="c in list" :key="c.id" class="item">
          <span class="ic"><Icon name="key" :size="18" /></span>
          <div class="l"><div class="k">{{ c.name }}</div><div class="d">{{ c.domain }} · {{ c.header_name }}: {{ c.value_hint }} · {{ relTime(c.updated_at) }}</div></div>
          <button class="round sm" aria-label="编辑" @click="open(c)"><Icon name="edit" :size="18" /></button>
          <button class="round sm" :aria-label="t('delete')" @click="remove(c.id)"><Icon name="trash" :size="18" /></button>
        </div>
        <p v-if="!list.length" class="empty">还没有凭证。需要登录才能看的网站或接口，可以在这里保存令牌。</p>
      </div>
      <div class="gtitle">最近的联网记录</div>
      <div class="group">
        <div v-for="e in log" :key="e.id" class="item">
          <span class="dot" :class="{ bad: e.blocked || (e.status ?? 0) >= 400 }" />
          <div class="l"><div class="k url">{{ e.url }}</div>
            <div class="d">{{ relTime(e.created_at) }}<template v-if="e.status"> · 状态 {{ e.status }}</template><template v-if="e.credential"> · 用了凭证“{{ e.credential }}”</template><template v-if="e.reason"> · {{ e.blocked ? '已拦截：' : '' }}{{ e.reason }}</template></div>
          </div>
        </div>
        <p v-if="!log.length" class="empty">还没有联网记录</p>
      </div>
    </div></div>
  </div>
</template>

<style scoped>
.round.sm { color:var(--text-2); }
.grow { flex:1 1 200px; }
.ic { width:36px; height:36px; border-radius:10px; display:grid; place-items:center; background:var(--accent-soft); color:var(--accent); flex:none; }
.dot { width:8px; height:8px; border-radius:50%; background:var(--accent); flex:none; }
.dot.bad { background:var(--danger); }
.url { font-size:13px; font-family:ui-monospace,Menlo,monospace; overflow-wrap:anywhere; font-weight:400; }
</style>
