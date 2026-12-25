<script setup lang="ts">
import { computed, nextTick, onMounted, reactive, ref } from 'vue'
import { useRouter } from 'vue-router'
import Icon from './Icon.vue'
import Mascot from './Mascot.vue'
import { del, post, put } from '../api'
import { errText, loadAssistants, store, sysText } from '../store'
import { toast } from '../session'
import { useConfirm } from '../confirm'
import { t, tr } from '../i18n'
import type { Assistant } from '../api/types/Assistant'

/** 新建或修改助手：手机上占满屏幕，电脑上是对话框。id 为 null 表示新建。 */
const p = defineProps<{ id: number | null }>()
const emit = defineEmits<{ close: [] }>()
const router = useRouter()
const cur = computed(() => store.assistants.find((a) => a.id === p.id))
const f = reactive({ name: '', avatar: 'yin', duty: '' })
const err = ref('')
const busy = ref(false)
const nameEl = ref<HTMLInputElement>()
const { armed, confirmed } = useConfirm()
const avatars = ['yin', 'mo', 'yun', 'ye', 'zi', 'yue']
const templates = [
  { avatar: 'ye', name: tr('周报手'), duty: tr('把我提到的工作整理成周报：完成、进行中、下周计划、需要的支持。写得简洁，不加空话。') },
  { avatar: 'yin', name: tr('早报员'), duty: tr('整理我关心的领域的新闻。每次挑三条，每条一句话，说明为什么重要，附来源链接。') },
  { avatar: 'zi', name: tr('论文搭子'), duty: tr('帮我读论文：先用五句话讲清问题、方法和结论，再指出实验里值得怀疑的地方。') },
  { avatar: 'yue', name: tr('行情哨'), duty: tr('查我关心的价格或汇率，和上次比较，变化明显时放在第一行说。') },
]
onMounted(() => {
  if (cur.value) Object.assign(f, { name: sysText(cur.value.name), avatar: cur.value.avatar, duty: cur.value.duty })
  nextTick(() => nameEl.value?.focus())
})
function use(x: (typeof templates)[number]) {
  Object.assign(f, x)
}
async function save() {
  err.value = ''
  busy.value = true
  try {
    // 默认名字按界面语言显示；没改过就存回原名。
    const name = cur.value && f.name === sysText(cur.value.name) ? cur.value.name : f.name
    const body = { name, avatar: f.avatar, duty: f.duty }
    const a = p.id ? await put<Assistant>(`/assistants/${p.id}`, body) : await post<Assistant>('/assistants', body)
    await loadAssistants().catch(() => {})
    if (p.id) {
      toast(tr('已保存'))
      emit('close')
    } else router.replace({ name: 'assistant', params: { id: a.id } })
  } catch (e) {
    err.value = errText(e, tr('保存失败'))
  } finally {
    busy.value = false
  }
}
async function remove() {
  if (!cur.value || !confirmed(cur.value.id)) return
  try {
    await del(`/assistants/${cur.value.id}`)
    await loadAssistants().catch(() => {})
    toast(tr('已删除，话题和任务转给了默认助手'))
    router.replace({ name: 'home' })
  } catch (e) {
    toast(errText(e))
  }
}
</script>

<template>
  <div class="ov" @click.self="emit('close')" @keydown.esc="emit('close')">
    <form class="dlg" role="dialog" aria-modal="true" :aria-label="id ? tr('修改助手') : tr('新建助手')" @submit.prevent="save">
      <header>
        <h2>{{ id ? tr('修改助手') : tr('新建助手') }}</h2>
        <button type="button" class="round sm" :aria-label="t('cancel')" @click="emit('close')"><Icon name="close" /></button>
      </header>
      <div class="bd">
        <label><span>{{ tr('名字') }}</span><input ref="nameEl" v-model="f.name" class="field" maxlength="20" :placeholder="tr('如 早报员')"></label>
        <div class="fld"><span>{{ tr('形象') }}</span>
          <div class="pick"><button v-for="(a, i) in avatars" :key="a" type="button" :class="{ on: f.avatar === a }" :aria-pressed="f.avatar === a" :aria-label="tr('形象 {0}', i + 1)" @click="f.avatar = a"><Mascot :name="a" :size="36" /></button></div>
        </div>
        <label><span>{{ tr('它负责什么') }}</span><textarea v-model="f.duty" class="field" rows="4" maxlength="2000" :placeholder="tr('写清楚做什么、怎么做、不要什么')" /></label>
        <p v-if="err" class="err">{{ err }}</p>
        <button class="btn pri go" :disabled="busy">{{ id ? t('save') : tr('创建并开始对话') }}</button>
        <template v-if="!id">
          <p class="or">{{ tr('或者从模板开始') }}</p>
          <div class="tpl"><button v-for="x in templates" :key="x.name" type="button" @click="use(x)"><Mascot :name="x.avatar" :size="32" />{{ x.name }}</button></div>
        </template>
        <template v-else-if="cur && !cur.is_primary">
          <button type="button" class="btn danger go" @click="remove">{{ armed === cur.id ? tr('再点一次确认删除') : tr('删除助手') }}</button>
          <p class="hintline">{{ tr('删除后，它的话题和定时任务会转给默认助手，任务照常运行；它记住的事会一起删除。') }}</p>
        </template>
      </div>
    </form>
  </div>
</template>

<style scoped>
.ov { position:fixed; inset:0; z-index:20; background:var(--bg); }
.dlg { height:100%; display:flex; flex-direction:column; background:var(--bg); }
header { display:flex; align-items:center; justify-content:space-between; padding:calc(10px + var(--sat)) 12px 10px 20px; border-bottom:1px solid var(--line); }
h2 { font-size:16px; font-weight:600; }
.bd { flex:1; overflow:auto; padding:18px 20px calc(24px + var(--sab)); display:flex; flex-direction:column; gap:16px; }
label, .fld { display:flex; flex-direction:column; gap:6px; }
label > span, .fld > span { font-size:14px; font-weight:600; }
.field { background:var(--surface); border-color:var(--line); }
.pick { display:flex; flex-wrap:wrap; gap:2px; }
.pick button { padding:7px; border-radius:14px; border:2px solid transparent; }
.pick button.on { border-color:var(--accent); background:var(--accent-soft); }
.go { width:100%; height:46px; flex:none; }
.or { font-size:13px; color:var(--text-3); margin-bottom:-8px; }
.tpl { display:grid; grid-template-columns:1fr 1fr; gap:8px; }
.tpl button { display:flex; gap:10px; align-items:center; padding:12px; border-radius:14px; border:1px solid var(--line); background:var(--surface); font-size:14px; text-align:left; min-width:0; }
@media (min-width:900px) {
  .ov { background:var(--scrim); display:grid; place-items:center; padding:24px; }
  .dlg { width:560px; height:auto; max-height:100%; border-radius:22px; overflow:hidden; }
}
</style>
