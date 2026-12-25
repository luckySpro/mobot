<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import Icon from './Icon.vue'
import { post } from '../api'
import { errText, fmtTokens } from '../store'
import { toast } from '../session'
import { t, tr } from '../i18n'
import { diffLines } from '../diff'
import type { SkillDraft } from '../api/types/SkillDraft'
import type { SkillDraftIn } from '../api/types/SkillDraftIn'
import type { SkillTrialResult } from '../api/types/SkillTrialResult'
import type { Skill } from '../api/types/Skill'
import type { Message } from '../api/types/Message'

/** 把一段对话沉淀成技能：生成草稿 → 回放当初的请求对比 → 保存 → 一键设为定时（前几次先审核）。 */
const p = defineProps<{
  conversationId: number
  messageId?: number | null
  draft?: SkillDraftIn | null
  /** 从助手提议的技能卡片打开：保存时就是确认那张卡片，不另存一份。 */
  cardIndex?: number | null
}>()
const emit = defineEmits<{ close: []; card: [Message] }>()
const router = useRouter()

const loading = ref(true)
const err = ref('')
const d = reactive({ name: '', description: '', body: '', sample_input: '', original_output: '', warnings: [] as string[] })
const charged = ref(0)
const replay = ref<SkillTrialResult | null>(null)
const replaying = ref(false)
const savedId = ref<number | null>(null)
const saving = ref(false)

onMounted(async () => {
  try {
    const r = await post<SkillDraft>(`/conversations/${p.conversationId}/distill`, { message_id: p.messageId ?? null, draft: p.draft ?? null })
    Object.assign(d, r)
    charged.value = r.charged
    ready = true
  } catch (e) {
    err.value = errText(e, tr('生成失败'))
  } finally {
    loading.value = false
  }
})

// 改了名称、用途或做法，之前的回放就不再对应要存的版本。
let ready = false
watch(
  () => [d.name, d.description, d.body],
  () => {
    if (!ready) return
    replay.value = null
    replaySeq++
    replaying.value = false
  },
  { flush: 'sync' },
)

const lines = computed(() => (replay.value ? diffLines(d.original_output, replay.value.text) : []))
const changed = computed(() => lines.value.filter((l) => l.kind !== 'same').length)

// 编辑后清掉对比时也让在途的回放作废，免得旧结果晚到又显示出来。
let replaySeq = 0
async function runReplay() {
  const n = ++replaySeq
  replaying.value = true
  err.value = ''
  try {
    const r = await post<SkillTrialResult>('/skills/replay', { name: d.name, body: d.body, input: d.sample_input })
    if (n === replaySeq) replay.value = r
  } catch (e) {
    if (n === replaySeq) err.value = errText(e, tr('回放失败'))
  } finally {
    if (n === replaySeq) replaying.value = false
  }
}

function skillMd() {
  const desc = d.description.replace(/\n/g, ' ')
  return `---\nname: ${d.name}\ndescription: ${desc}\n---\n\n${d.body}\n`
}
async function save() {
  saving.value = true
  err.value = ''
  try {
    if (p.cardIndex != null && p.messageId != null) {
      const m = await post<Message>(`/messages/${p.messageId}/cards/${p.cardIndex}`, {
        accept: true,
        value: null,
        skill: { name: d.name, description: d.description, body: d.body },
      })
      emit('card', m)
      savedId.value = m.cards[p.cardIndex]?.result_id ?? null
    } else {
      savedId.value = (await post<Skill>('/skills', { source: 'paste', text: skillMd() })).id
    }
    toast(tr('已存成技能'))
  } catch (e) {
    err.value = errText(e, tr('保存失败'))
  } finally {
    saving.value = false
  }
}
function schedule() {
  if (savedId.value == null) return
  router.push({ name: 'task', params: { id: 'new' }, query: { title: d.name, prompt: d.sample_input, skill: savedId.value, review: 'first' } })
  emit('close')
}
</script>

<template>
  <div class="ov" @click.self="emit('close')" @keydown.esc="emit('close')">
    <div class="dlg" role="dialog" aria-modal="true" :aria-label="tr('存成技能')">
      <header>
        <h2>{{ tr('存成技能') }}</h2>
        <button type="button" class="round sm" :aria-label="t('cancel')" @click="emit('close')"><Icon name="close" /></button>
      </header>
      <div class="bd">
        <p v-if="loading" class="hint">{{ tr('正在从对话里整理做法…') }}</p>
        <template v-else-if="d.body">
          <p class="hint">{{ tr('只记下做法（步骤和格式），不记这次的具体内容；你的偏好请用“记住”。') }}<template v-if="charged"> {{ tr('整理扣了 {0} 额度。', fmtTokens(charged)) }}</template></p>
          <label><span>{{ tr('名称') }}</span><input v-model="d.name" class="field" maxlength="40" :disabled="savedId != null"><small class="hint">{{ tr('以后在对话里用 /{0} 调用', d.name) }}</small></label>
          <label><span>{{ tr('用途') }}</span><input v-model="d.description" class="field" maxlength="200" :disabled="savedId != null"></label>
          <label><span>{{ tr('做法') }}</span><textarea v-model="d.body" class="field" rows="7" :disabled="savedId != null" /></label>
          <p v-for="w in d.warnings" :key="w" class="warnbox">{{ w }}</p>

          <div class="fld">
            <span>{{ tr('回放测试') }}</span>
            <p class="hint">{{ tr('用这个技能重新做一遍当初的请求，和当初的回答对比，看看是否稳定。') }}</p>
            <div v-if="d.sample_input" class="sample"><Icon name="chat" :size="16" /><span>{{ d.sample_input }}</span></div>
            <p v-else class="hint">{{ tr('对话里没找到可回放的请求。') }}</p>
            <button v-if="d.sample_input" type="button" class="btn sec" :disabled="replaying || !d.body.trim()" @click="runReplay"><Icon name="play" :size="18" />{{ replaying ? tr('正在回放…') : replay ? tr('再回放一次') : tr('回放') }}</button>
          </div>
          <div v-if="replay" class="fld">
            <span>{{ changed ? tr('和当初的回答有 {0} 行不同', changed) : tr('和当初的回答一致') }}</span>
            <p class="hint">{{ replay.model }} · {{ tr('用了 {0} token', fmtTokens(replay.input_tokens + replay.output_tokens)) }}<template v-if="replay.charged"> · {{ tr('扣 {0}', fmtTokens(replay.charged)) }}</template></p>
            <div class="diff" role="region" :aria-label="tr('对比')">
              <div v-for="(l, i) in lines" :key="i" :class="l.kind"><i>{{ l.kind === 'add' ? '+' : l.kind === 'del' ? '−' : ' ' }}</i>{{ l.text || ' ' }}</div>
            </div>
            <p class="hint legend"><span class="del">− {{ tr('当初') }}</span><span class="add">+ {{ tr('回放') }}</span></p>
          </div>
        </template>
        <p v-if="err" class="err">{{ err }}</p>
      </div>
      <footer v-if="!loading && d.body">
        <template v-if="savedId == null">
          <button type="button" class="btn sec" @click="emit('close')">{{ t('cancel') }}</button>
          <button type="button" class="btn pri" :disabled="saving || !d.name.trim() || !d.body.trim()" @click="save"><Icon name="spark" :size="18" />{{ tr('存下来') }}</button>
        </template>
        <template v-else>
          <span class="ok"><Icon name="check" :size="18" />{{ tr('已存成技能') }}</span>
          <button type="button" class="btn sec" @click="emit('close')">{{ tr('完成') }}</button>
          <button type="button" class="btn pri" @click="schedule"><Icon name="clock" :size="18" />{{ tr('设为定时') }}</button>
        </template>
      </footer>
    </div>
  </div>
</template>

<style scoped>
.ov { position:fixed; inset:0; z-index:20; background:var(--bg); }
.dlg { height:100%; display:flex; flex-direction:column; background:var(--bg); }
header { display:flex; align-items:center; justify-content:space-between; padding:calc(10px + var(--sat)) 12px 10px 20px; border-bottom:1px solid var(--line); }
h2 { font-size:16px; font-weight:600; }
.bd { flex:1; overflow:auto; padding:18px 20px 20px; display:flex; flex-direction:column; gap:16px; min-width:0; }
label, .fld { display:flex; flex-direction:column; gap:6px; min-width:0; }
label > span, .fld > span { font-size:14px; font-weight:600; }
.field { background:var(--surface); border-color:var(--line); }
textarea.field { font-family:ui-monospace,Menlo,monospace; font-size:13px; line-height:1.5; }
.hint { font-size:13px; color:var(--text-3); }
.sample { display:flex; gap:8px; align-items:flex-start; background:var(--raise); border-radius:12px; padding:10px 12px; font-size:14px; overflow-wrap:anywhere; }
.sample svg { flex:none; margin-top:2px; color:var(--text-3); }
.fld .btn { align-self:flex-start; }
.diff { max-height:300px; overflow:auto; border:1px solid var(--line); border-radius:12px; background:var(--surface); font-size:13px; line-height:1.55; padding:6px 0; }
.diff div { padding:0 10px; white-space:pre-wrap; overflow-wrap:anywhere; }
.diff i { display:inline-block; width:16px; font-style:normal; color:var(--text-3); }
.diff .add, .legend .add { background:var(--accent-soft); color:var(--accent); }
.diff .del, .legend .del { background:var(--danger-bg); color:var(--danger); }
.legend { display:flex; gap:8px; }
.legend span { padding:1px 8px; border-radius:8px; }
footer { display:flex; gap:8px; justify-content:flex-end; align-items:center; flex-wrap:wrap; padding:12px 20px calc(12px + var(--sab)); border-top:1px solid var(--line); }
.ok { display:flex; align-items:center; gap:6px; color:var(--accent); font-size:14px; margin-right:auto; }
@media (min-width:900px) {
  .ov { background:var(--scrim); display:grid; place-items:center; padding:24px; }
  .dlg { width:640px; height:auto; max-height:100%; border-radius:22px; overflow:hidden; }
}
</style>
