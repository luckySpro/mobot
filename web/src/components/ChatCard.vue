<script setup lang="ts">
import { computed, ref } from 'vue'
import Icon from './Icon.vue'
import { HttpError, post } from '../api'
import { errText, fmtTokens, schedText, store } from '../store'
import { toast } from '../session'
import { tr } from '../i18n'
import type { ChatCard } from '../api/types/ChatCard'
import type { Message } from '../api/types/Message'

/** 助手提议的一件事：建定时任务、存技能、记住偏好、填凭证。用户点确认才生效。 */
const p = defineProps<{ card: ChatCard; messageId: number; index: number }>()
const emit = defineEmits<{ change: [Message]; stale: []; replay: [{ name: string; description: string; body: string }] }>()
const d = computed(() => p.card.data)
const value = ref('')
const acting = ref(false)
const open = ref(false)

const head = computed(() => ({ task: tr('建一个定时任务？'), skill: tr('存成技能？'), memory: tr('要记住这件事吗？'), credential: tr('需要一个凭证') })[d.value.kind])
const yes = computed(() => ({ task: tr('建好并启用'), skill: tr('存下来'), memory: tr('记住'), credential: tr('加密保存') })[d.value.kind])
const done = computed(() => ({ task: tr('已建好并启用'), skill: tr('已存成技能'), memory: tr('已记住'), credential: tr('凭证已保存') })[d.value.kind])
const icon = computed(() => ({ task: 'clock', skill: 'spark', memory: 'bookmark', credential: 'key' })[d.value.kind])
const to = computed(() => {
  if (d.value.kind === 'task') return { name: 'task', params: { id: p.card.result_id ?? '' } }
  return { name: d.value.kind === 'skill' ? 'skills' : 'credentials' }
})

async function act(accept: boolean) {
  if (acting.value) return
  acting.value = true
  try {
    emit('change', await post<Message>(`/messages/${p.messageId}/cards/${p.index}`, { accept, value: value.value || null }))
    value.value = ''
    if (accept) store.infoTick++
  } catch (e) {
    toast(errText(e))
    // 已在别处处理过：让对话取回最新状态。
    if (e instanceof HttpError && e.status === 409) emit('stale')
  } finally {
    acting.value = false
  }
}
</script>

<template>
  <div v-if="card.state !== 'pending'" class="end">
    <Icon :name="card.state === 'done' ? icon : 'close'" :size="16" />
    <span class="g">{{ card.state === 'done' ? done : tr('没有采用') }} · {{ d.kind === 'task' ? d.title : d.kind === 'memory' ? d.content : d.name }}</span>
    <RouterLink v-if="card.state === 'done' && d.kind !== 'memory' && (d.kind !== 'task' || card.result_id)" :to="to">{{ tr('查看') }}</RouterLink>
  </div>
  <form v-else class="prop" @submit.prevent="act(true)">
    <div class="h"><Icon :name="icon" :size="18" />{{ head }}</div>
    <template v-if="d.kind === 'task'">
      <b>{{ d.title }}</b>
      <p>{{ schedText(d.schedule_text) }} · {{ d.timezone }}<template v-if="d.use_web"> · {{ tr('会联网') }}</template></p>
      <p class="body" :class="{ open }" @click="open = !open">{{ d.prompt }}</p>
      <p>{{ tr('结果发到这个对话') }}<template v-if="d.tokens"> · {{ tr('按刚才试做的用量，每次约 {0} token', fmtTokens(d.tokens)) }}</template></p>
    </template>
    <template v-else-if="d.kind === 'memory'">
      <b>{{ d.content }}</b>
      <p>{{ tr('以后的对话和任务都会记得，可以在助手资料里修改或删除。') }}</p>
    </template>
    <template v-else-if="d.kind === 'skill'">
      <b>/{{ d.name }}</b>
      <p>{{ d.description }}</p>
      <p class="body" :class="{ open }" @click="open = !open">{{ d.body }}</p>
      <p v-for="w in d.warnings" :key="w" class="warn">{{ w }}</p>
      <button v-if="card.state === 'pending'" type="button" class="link" @click="emit('replay', { name: d.name, description: d.description, body: d.body })"><Icon name="play" :size="16" />{{ tr('先回放测试，再决定存不存') }}</button>
    </template>
    <template v-else>
      <b>{{ d.name }}</b>
      <p>{{ d.reason }}</p>
      <p>{{ tr('只用于 {0}，放在请求头 {1}', d.domain, d.header_name) }}</p>
      <input v-model="value" class="field" type="password" autocomplete="off" :placeholder="d.header_name === 'Authorization' ? 'Bearer …' : ''" :aria-label="tr('凭证的值')">
      <p>{{ tr('加密保存在服务器，不会发给模型。') }}</p>
    </template>
    <div class="acts">
      <button class="btn pri" :disabled="acting || (d.kind === 'credential' && !value.trim())">{{ yes }}</button>
      <button type="button" class="btn sec" :disabled="acting" @click="act(false)">{{ tr('不用了') }}</button>
    </div>
  </form>
</template>

<style scoped>
.prop { background:var(--surface); border:1px solid var(--line); border-radius:16px; padding:14px; display:flex; flex-direction:column; gap:6px; max-width:480px; overflow-wrap:anywhere; }
.h { display:flex; align-items:center; gap:6px; font-size:13px; font-weight:600; color:var(--accent); }
.prop p { font-size:14px; color:var(--text-2); }
.prop .body { white-space:pre-wrap; color:var(--text-3); display:-webkit-box; -webkit-line-clamp:3; -webkit-box-orient:vertical; overflow:hidden; cursor:pointer; }
.prop .body.open { display:block; }
.prop .warn { color:var(--warn); }
.acts { display:flex; flex-wrap:wrap; gap:8px; margin-top:6px; }
.end { display:flex; align-items:center; gap:8px; font-size:14px; color:var(--text-2); background:var(--raise); border-radius:12px; padding:9px 12px; max-width:480px; }
.end svg { color:var(--accent); }
.g { flex:1; min-width:0; overflow-wrap:anywhere; }
.end a { font-weight:600; text-decoration:none; flex:none; }
.link { display:inline-flex; align-items:center; gap:6px; color:var(--accent); background:none; border:0; padding:4px 0; font:inherit; font-size:14px; cursor:pointer; }
</style>
