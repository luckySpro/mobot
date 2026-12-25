<script setup lang="ts">
import { computed, onMounted, reactive, ref } from 'vue'
import { useRouter } from 'vue-router'
import Icon from './Icon.vue'
import { get, post, put } from '../api'
import { errText, sysText } from '../store'
import { toast } from '../session'
import { renderMarkdown } from '../md'
import { t, tr } from '../i18n'
import type { DiscoverPage } from '../api/types/DiscoverPage'
import type { Post } from '../api/types/Post'
import type { PostDraft } from '../api/types/PostDraft'
import type { PostSource } from '../api/types/PostSource'

/** 发布结果或回答到“发现”，或修改已发布的作品：先看到别人会看到的样子，再确认公开。 */
const p = defineProps<{ source?: PostSource; editing?: Post }>()
const emit = defineEmits<{ close: []; done: [] }>()
const router = useRouter()
const ready = ref(false)
const draft = ref<PostDraft | null>(null)
const cats = ref<string[]>([])
const f = reactive({ title: '', description: '', category: '', content: '', confirm_private: false, open_subscription: false })
const editText = ref(false)
const err = ref('')
const busy = ref(false)
const warn = computed(() => {
  const u = draft.value?.private_use
  if (!draft.value || u === '') return ''
  if (u == null) return tr('这是以前的内容，没有记录它是否用过你的记忆或私人凭证。')
  if (u === 'memory') return tr('生成这份内容时用到了你的记忆等私人内容。')
  if (u === 'credential') return tr('生成这份内容时用你的私人凭证访问过网站。')
  return tr('生成这份内容时用到了你的记忆，也用私人凭证访问过网站。')
})
onMounted(async () => {
  try {
    if (p.editing) {
      cats.value = (await get<DiscoverPage>('/discover')).categories
      const { title, description, category, content } = p.editing
      Object.assign(f, { title, description, category, content })
    } else {
      const d = await post<PostDraft>('/posts/draft', p.source)
      if (d.post_id) {
        toast(tr('这条已经发布过，为你打开'))
        emit('close')
        router.push({ name: 'post', params: { id: d.post_id } })
        return
      }
      draft.value = d
      cats.value = d.categories
      Object.assign(f, { title: sysText(d.title), content: d.content })
    }
    ready.value = true
  } catch (e) {
    toast(errText(e, tr('加载失败')))
    emit('close')
  }
})
async function submit() {
  err.value = ''
  if (!f.category) return (err.value = tr('选一个分类，别人更容易找到'))
  busy.value = true
  try {
    if (p.editing) {
      await put(`/posts/${p.editing.id}`, { ...f, source: null })
      toast(tr('已更新'))
      emit('done')
    } else {
      const x = await post<Post>('/posts', { ...f, source: p.source })
      toast(tr('已分享到发现'))
      emit('done')
      router.push({ name: 'post', params: { id: x.id } })
    }
  } catch (e) {
    err.value = errText(e, tr('分享失败'))
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <div v-if="ready" class="ov" @click.self="emit('close')" @keydown.esc="emit('close')">
    <form class="dlg" role="dialog" aria-modal="true" :aria-label="tr('分享到发现')" @submit.prevent="submit">
      <header>
        <h2>{{ editing ? tr('修改作品') : tr('分享到发现') }}</h2>
        <button type="button" class="round sm" :aria-label="t('cancel')" @click="emit('close')"><Icon name="close" /></button>
      </header>
      <div class="bd">
        <label><span>{{ tr('标题') }}</span><input v-model="f.title" class="field" maxlength="40" required></label>
        <label><span>{{ tr('简介') }}</span><input v-model="f.description" class="field" maxlength="300" :placeholder="tr('一句话说明值得看的地方（可选）')"></label>
        <div class="fld"><span>{{ tr('分类') }}</span>
          <div class="cats"><button v-for="c in cats" :key="c" type="button" :class="{ on: f.category === c }" :aria-pressed="f.category === c" @click="f.category = c">{{ sysText(c) }}</button></div>
        </div>
        <div class="fld">
          <div class="fh"><span>{{ tr('别人会看到的正文') }}</span><button type="button" class="lnk" @click="editText = !editText"><Icon :name="editText ? 'eye' : 'edit'" :size="16" />{{ editText ? tr('预览') : tr('删改') }}</button></div>
          <textarea v-if="editText" v-model="f.content" class="field txt" rows="12" maxlength="20000" :aria-label="tr('正文')" />
          <div v-else class="pv md" v-html="renderMarkdown(f.content)" />
          <p class="hintline">{{ tr('只公开上面的标题、简介和正文，不包含提示词和对话。之后修改原来的结果，这里不会跟着变。') }}</p>
        </div>
        <div v-if="warn" class="warnbox">
          <p>{{ warn }}</p>
          <label class="check"><input v-model="f.confirm_private" type="checkbox">{{ tr('我看过全文，没有不想公开的内容') }}</label>
        </div>
        <label v-if="draft?.can_open" class="check open"><input v-model="f.open_subscription" type="checkbox"><span>{{ tr('同时开放订阅') }}<small>{{ tr('别人可以订阅这个任务，之后每次更新都收到同一份结果，一起分担 token。开放后任务不再使用你的记忆和私人凭证。') }}</small></span></label>
        <p v-if="err" class="err" role="alert">{{ err }}</p>
        <button class="btn pri go" :disabled="busy || (!!warn && !f.confirm_private)">{{ editing ? t('save') : tr('公开发布') }}</button>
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
.bd > label:not(.check), .fld { display:flex; flex-direction:column; gap:6px; }
label:not(.check) > span, .fld > span, .fh > span { font-size:14px; font-weight:600; }
.field { background:var(--surface); border-color:var(--line); }
.cats { display:flex; flex-wrap:wrap; gap:8px; }
.cats button { padding:7px 14px; border-radius:16px; background:var(--raise); color:var(--text-2); font-size:14px; }
.cats button.on { background:var(--accent); color:var(--on-accent); font-weight:600; }
.fh { display:flex; justify-content:space-between; align-items:center; }
.lnk { display:inline-flex; gap:4px; align-items:center; font-size:13px; color:var(--accent); }
.pv { max-height:280px; overflow:auto; background:var(--surface); border:1px solid var(--line); border-radius:12px; padding:12px 14px; font-size:14px; overflow-wrap:anywhere; }
.txt { min-height:240px; }
.warnbox { display:flex; flex-direction:column; gap:8px; }
.check { display:flex; }
.open { align-items:flex-start; }
.open span { display:flex; flex-direction:column; gap:2px; color:var(--text); }
.open small { color:var(--text-3); font-size:12px; }
.go { width:100%; height:46px; flex:none; }
.md :deep(p) { margin:0 0 6px; }
.md :deep(ul), .md :deep(ol) { padding-left:20px; margin:0 0 6px; }
.md :deep(pre) { background:var(--raise); padding:10px; border-radius:10px; overflow-x:auto; }
@media (min-width:900px) {
  .ov { background:var(--scrim); display:grid; place-items:center; padding:24px; }
  .dlg { width:600px; height:auto; max-height:100%; border-radius:22px; overflow:hidden; }
}
</style>
