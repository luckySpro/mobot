<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import Icon from '../components/Icon.vue'
import Mascot from '../components/Mascot.vue'
import ChatCard from '../components/ChatCard.vue'
import PublishForm from '../components/PublishForm.vue'
import SkillDistill from '../components/SkillDistill.vue'
import type { SkillDraftIn } from '../api/types/SkillDraftIn'
import { del, get, post, streamPost, HttpError } from '../api'
import { payLabel, tr } from '../i18n'
import { session, toast } from '../session'
import { errText, fmtTokens, loadConvs, loadUsage, schedText, stateText, store, storeEpoch, sysText } from '../store'
import { renderMarkdown } from '../md'
import type { Assistant } from '../api/types/Assistant'
import type { Conversation } from '../api/types/Conversation'
import type { Message } from '../api/types/Message'
import type { PostSource } from '../api/types/PostSource'
import type { ChatStep } from '../api/types/ChatStep'
import type { ChatEvent } from '../api/types/ChatEvent'

const route = useRoute()
const router = useRouter()
/** 在助手页里显示当前话题；单独打开 /chat/:id 时显示旧话题、任务记录或订阅。 */
const props = defineProps<{ conversationId?: number; assistant?: Assistant }>()
const emit = defineEmits<{ newTopic: [] }>()
const id = props.conversationId ?? Number(route.params.id)
const msgs = ref<Message[]>([])
const loading = ref(true)
const notFound = ref(false)
const draft = ref('')
/** 本页正在读的回答数：中途补充时，旧的收尾和新的开始会短暂重叠。 */
const running = ref(0)
/** 换页或刷新后，服务器上可能还有没说完的回答。 */
const remote = computed(() => !running.value && msgs.value.some((m) => m.status === 'streaming'))
const busy = computed(() => running.value > 0 || remote.value)
const stopping = ref(false)
/** 已发出、服务器还没回应：这时不再发下一条，保证先后顺序。 */
const starting = ref(false)
const blocked = ref<{ code: string; message: string } | null>(null)
const confirmDelete = ref(false)
const scroller = ref<HTMLElement>()
const input = ref<HTMLTextAreaElement>()

/** 很久以前的话题不在列表里，单独取。 */
const old = ref<Conversation>()
const conv = computed(() => store.convs.find((c) => c.id === id) ?? old.value)
const owner = computed(() => props.assistant ?? store.assistants.find((a) => a.id === conv.value?.assistant_id))
const isSub = computed(() => conv.value?.kind === 'subscription')
const face = computed(() => owner.value?.avatar ?? 'yun')
const who = computed(() => (owner.value ? sysText(owner.value.name) : isSub.value ? tr('订阅') : ''))
const title = computed(() => (props.assistant ? who.value : conv.value ? sysText(conv.value.title) : ''))
const backTo = computed(() => (props.assistant || !owner.value ? { name: 'home' } : { name: 'assistant', params: { id: owner.value.id } }))
const ideas = [tr('用三句话解释什么是大模型的上下文窗口'), tr('帮我把这周做的事整理成一份周报提纲'), tr('推荐 3 篇适合入门 AI Agent 的文章，并说明理由')]
function useIdea(s: string) {
  draft.value = s
  nextTick(() => {
    autosize()
    input.value?.focus()
  })
}
// 定时任务的结果会出现在当前话题里：助手有新动静且没在对话时重新取消息。
watch(() => props.assistant?.updated_at, async () => {
  if (busy.value || loading.value) return
  const list = await get<Message[]>(`/conversations/${id}/messages`).catch(() => null)
  if (!list || busy.value) return
  msgs.value = list
  follow()
})
// 接不上原来的流时，隔一会儿取一次，直到说完。
let timer: number | undefined
watch(remote, (on) => {
  clearInterval(timer)
  if (on) timer = window.setInterval(async () => {
    const list = await get<Message[]>(`/conversations/${id}/messages`).catch(() => null)
    if (list && remote.value) {
      msgs.value = list
      follow()
    }
  }, 2000)
})
onUnmounted(() => clearInterval(timer))
const coarse = window.matchMedia('(pointer: coarse)').matches

function scrollDown() {
  nextTick(() => scroller.value?.scrollTo({ top: scroller.value.scrollHeight }))
}

/** 只有本来就停在底部时才跟随新内容，往上翻看时不打断。 */
function follow() {
  const el = scroller.value
  if (el && el.scrollHeight - el.scrollTop - el.clientHeight < 80) scrollDown()
}

function autosize() {
  const el = input.value
  if (!el) return
  el.style.height = 'auto'
  el.style.height = Math.min(el.scrollHeight, 180) + 'px'
}

async function load() {
  try {
    msgs.value = await get<Message[]>(`/conversations/${id}/messages`)
    if (!store.convsLoaded) await loadConvs()
    if (!props.assistant && !conv.value) old.value = await get<Conversation>(`/conversations/${id}`)
  } catch (e) {
    if (e instanceof HttpError && e.status === 404) notFound.value = true
    else toast(e instanceof HttpError ? e.message : tr('加载失败'))
  } finally {
    loading.value = false
    scrollDown()
    nextTick(autosize)
  }
}

const subtitle = computed(() => {
  if (props.assistant) return stateText(props.assistant) || props.assistant.duty || (props.assistant.is_primary ? tr('通用助手') : '')
  const c = conv.value
  if (!c) return ''
  if (c.kind === 'task') return tr('定时任务 · {0}', schedText(c.schedule_text))
  if (c.kind === 'subscription') return tr('订阅 · {0}', schedText(c.schedule_text))
  return tr('{0} · 以前的话题', who.value)
})
async function runNow() {
  const tid = conv.value?.task_id
  if (!tid) return
  try {
    await post(`/tasks/${tid}/run`, { model_id: null })
    toast(tr('已开始运行，结果稍后出现在这里'))
    setTimeout(async () => {
      msgs.value = await get<Message[]>(`/conversations/${id}/messages`).catch(() => msgs.value)
      scrollDown()
    }, 5000)
  } catch (e) {
    toast(errText(e, tr('运行失败')))
  }
}

function meta(m: Message): string {
  if (m.role !== 'assistant' || m.status !== 'done') return ''
  const parts = [m.stopped ? tr('已停下') : '', m.kind === 'result' ? m.task_title || tr('定时结果') : '', m.model ?? '']
  if (m.input_tokens != null) parts.push(`${fmtTokens((m.input_tokens ?? 0) + (m.output_tokens ?? 0))} token`)
  if (m.key_source === 'own') parts.push(m.charged ? tr('自有 Key · 扣 {0}', fmtTokens(m.charged)) : tr('自有 Key · 不扣额度'))
  else if (m.charged != null) parts.push(tr('扣 {0}', fmtTokens(m.charged)))
  return parts.filter(Boolean).join(' · ')
}

const shareSrc = ref<PostSource | null>(null)
/** 订阅会话不属于任何助手，里面是别人的内容，追问的回答也不能发布。 */
const foreign = computed(() => !props.assistant && conv.value?.assistant_id == null)
/** 能分享的内容：自己对话里的回答，和自己任务的结果。 */
function shareable(m: Message): PostSource | null {
  if (foreign.value || m.role !== 'assistant' || m.status !== 'done' || !m.content) return null
  if (m.kind === 'chat') return { source: 'message', id: m.id }
  return m.kind === 'result' && m.run_id ? { source: 'run', id: m.run_id } : null
}
function host(s: ChatStep) {
  try {
    return new URL(s.url).host
  } catch {
    return s.url
  }
}
function replace(m: Message) {
  const i = msgs.value.findIndex((x) => x.id === m.id)
  if (i >= 0) msgs.value[i] = m
}
/** 用服务器上的内容更新已显示的消息；正在接收的那条不动。 */
async function refresh() {
  const list = await get<Message[]>(`/conversations/${id}/messages`).catch(() => [])
  for (const m of list) if (m.status !== 'streaming') replace(m)
}
async function stop() {
  stopping.value = true
  try {
    await post(`/conversations/${id}/stop`)
  } catch (e) {
    toast(errText(e))
  } finally {
    stopping.value = false
  }
}

/** 回答途中也能发：服务器会先停下当前回答，再按新的要求继续。 */
async function send() {
  const text = draft.value.trim()
  if (!text || starting.value) return
  // 刷新前没说完的那条会被这次发送停下，开始后取回它的最终内容。
  const stale = remote.value
  const epoch = storeEpoch()
  running.value++
  starting.value = true
  blocked.value = null
  draft.value = ''
  nextTick(autosize)
  let streaming: Message | null = null
  try {
    await streamPost(`/conversations/${id}/messages`, { content: text, timezone: Intl.DateTimeFormat().resolvedOptions().timeZone || null }, (_name, ev: ChatEvent) => {
      if (ev.type === 'start') {
        starting.value = false
        if (stale) refresh()
        msgs.value.push(ev.user_message)
        scrollDown()
        streaming = {
          id: ev.assistant_id, role: 'assistant', content: '', status: 'streaming', model: ev.model, key_source: ev.key_source,
          input_tokens: null, output_tokens: null, charged: null, created_at: ev.user_message.created_at, kind: 'chat', run_id: null, task_title: null,
          cards: [], steps: [], stopped: false,
        }
        msgs.value.push(streaming)
        streaming = msgs.value[msgs.value.length - 1]
      } else if (ev.type === 'delta' && streaming) {
        streaming.content += ev.text
      } else if (ev.type === 'step' && streaming) {
        streaming.steps.push(ev.step)
      } else if (ev.type === 'done') {
        replace(ev.message)
        if (store.usage && epoch === storeEpoch()) store.usage.balance = ev.balance
      } else if (ev.type === 'error' && streaming) {
        streaming.status = 'error'
        streaming.content = streaming.content || ev.message
      }
      follow()
    })
  } catch (e) {
    draft.value ||= text
    if (e instanceof HttpError && (e.body.code === 'quota_exhausted' || e.body.code === 'unavailable')) blocked.value = { code: e.body.code, message: e.message }
    else toast(e instanceof HttpError ? e.message : tr('发送失败'))
  } finally {
    running.value--
    starting.value = false
    loadConvs().catch(() => {})
    loadUsage()
    follow()
  }
}

function onKey(e: KeyboardEvent) {
  if (e.key === 'Enter' && !e.shiftKey && !coarse && !e.isComposing) {
    e.preventDefault()
    send()
  }
}

async function remove() {
  if (!confirmDelete.value) {
    confirmDelete.value = true
    setTimeout(() => (confirmDelete.value = false), 3000)
    return
  }
  try {
    await del(`/conversations/${id}`)
  } catch (e) {
    return toast(errText(e))
  }
  store.convs = store.convs.filter((c) => c.id !== id)
  toast(tr('话题已删除'))
  router.replace(backTo.value)
}

onMounted(load)

// 存成技能：从整段对话生成，或给对话里提议的技能做回放测试。
const distill = ref<{ messageId: number | null; draft: SkillDraftIn | null; cardIndex?: number } | null>(null)
const canDistill = computed(() => !notFound.value && conv.value?.kind !== 'task' && conv.value?.kind !== 'subscription' && msgs.value.some((m) => m.role === 'user'))
</script>

<template>
  <div class="page">
    <div class="chead">
      <RouterLink :to="backTo" class="round sm" :class="{ back: assistant || isSub }" :aria-label="tr('返回')"><Icon name="back" /></RouterLink>
      <Mascot :name="face" :size="36" />
      <div class="t"><div class="n">{{ title }}</div><div class="s">{{ subtitle }}<span v-if="conv?.kind === 'subscription'" class="narrow"> · {{ payLabel(conv.pay_mode) }}</span></div></div>
      <span v-if="conv?.kind === 'subscription'" class="pay" :data-pay="conv.pay_mode">{{ payLabel(conv.pay_mode) }}</span>
      <RouterLink v-if="isSub && conv?.share_id" :to="{ name: 'share', params: { id: conv.share_id } }" class="round sm" :aria-label="tr('查看订阅详情')" :title="tr('查看订阅详情')"><Icon name="compass" :size="20" /></RouterLink>
      <template v-if="conv?.kind === 'task' && conv.task_id">
        <button class="round sm" :aria-label="tr('立即运行')" @click="runNow"><Icon name="play" :size="18" /></button>
        <RouterLink :to="{ name: 'task', params: { id: conv.task_id } }" class="round sm" :aria-label="tr('任务设置')"><Icon name="sliders" :size="18" /></RouterLink>
      </template>
      <button v-if="canDistill" class="round sm" :aria-label="tr('存成技能')" :title="tr('存成技能')" @click="distill = { messageId: null, draft: null }"><Icon name="spark" :size="20" /></button>
      <template v-if="assistant">
        <button class="round sm" :aria-label="tr('开始新话题')" :title="tr('开始新话题')" :disabled="busy" @click="emit('newTopic')"><Icon name="plus" :size="20" /></button>
        <RouterLink :to="{ name: 'assistant-info', params: { id: assistant.id } }" class="round sm infob" :aria-label="tr('助手资料')"><Icon name="more" /></RouterLink>
      </template>
      <button v-else-if="!notFound && conv?.kind !== 'task'" class="round sm del" :class="{ warn: confirmDelete }" :aria-label="confirmDelete ? tr('再点一次确认删除') : tr('删除话题')" @click="remove">
        <span v-if="confirmDelete" class="cf">{{ tr('确认删除') }}</span><Icon v-else name="trash" :size="20" />
      </button>
    </div>
    <div ref="scroller" class="msgs">
      <div class="wrap">
        <p v-if="loading" class="empty">{{ tr('加载中…') }}</p>
        <p v-else-if="notFound" class="empty">{{ tr('话题不存在或已删除。') }}</p>
        <template v-else>
          <div v-if="!msgs.length" class="bot"><Mascot :name="face" :size="32" /><div class="col">
            <div class="txt">{{ tr('你好，{0}。我是{1}，有什么事直接说就好。', session.user?.display_name || session.user?.username, who) }}</div>
            <div v-if="assistant?.is_primary" class="ideas"><button v-for="i in ideas" :key="i" @click="useIdea(i)">{{ i }}</button></div>
          </div></div>
          <template v-for="m in msgs" :key="m.id">
            <div v-if="m.kind === 'notice'" class="notice">{{ m.content }}</div>
            <div v-else-if="m.role === 'user'" class="me-msg">{{ m.content }}</div>
            <div v-else class="bot">
              <Mascot :name="face" :size="32" />
              <div class="col">
                <div v-if="m.status === 'error'" class="card errc"><div class="ch">{{ tr('没有完成') }}</div><p>{{ m.content }}</p></div>
                <template v-else>
                  <component :is="m.steps.length > 2 ? 'details' : 'div'" v-if="m.steps.length" class="steps">
                    <summary v-if="m.steps.length > 2"><Icon name="globe" :size="14" />{{ tr('看了 {0} 个网页', m.steps.filter((s) => s.ok).length) }}</summary>
                    <span v-for="(s, i) in m.steps" :key="i" :class="{ no: !s.ok }" :title="s.url"><Icon name="globe" :size="14" />{{ s.ok ? tr('看了 {0}', host(s)) : tr('打不开 {0}', host(s)) }}</span>
                  </component>
                  <div v-if="m.content" class="txt md" v-html="renderMarkdown(m.content)" />
                  <span v-if="m.status === 'streaming'" class="typing" role="status" :aria-label="tr('正在回复')"><i /><i /><i /></span>
                  <ChatCard v-for="(c, i) in m.cards" :key="i" :card="c" :message-id="m.id" :index="i" @change="replace" @stale="refresh" @replay="(dr) => (distill = { messageId: m.id, draft: dr, cardIndex: i })" />
                </template>
                <div v-if="meta(m)" class="meta">{{ meta(m) }}<button v-if="shareable(m)" class="shr" @click="shareSrc = shareable(m)"><Icon name="share" :size="14" />{{ tr('分享') }}</button></div>
              </div>
            </div>
          </template>
          <div v-if="blocked" class="card ask">
            <div class="ch">{{ blocked.code === 'quota_exhausted' ? tr('额度用完了') : tr('还不能对话') }}</div>
            <p>{{ blocked.message }}</p>
            <div class="acts">
              <RouterLink v-if="blocked.code === 'quota_exhausted'" :to="{ name: 'usage' }" class="btn pri">{{ tr('充值或兑换') }}</RouterLink>
              <RouterLink :to="{ name: 'keys' }" class="btn sec">{{ tr('填写自己的 Key') }}</RouterLink>
            </div>
          </div>
        </template>
      </div>
    </div>
    <div v-if="!notFound" class="composer"><div class="box">
      <textarea
        ref="input" v-model="draft" rows="1" :placeholder="busy ? tr('可以随时补充要求') : conv?.kind === 'task' || isSub ? tr('对结果追问') : tr('交代一件事，输入 / 使用技能')" :aria-label="tr('消息')"
        @input="autosize" @keydown="onKey"
      />
      <button v-if="busy && !draft.trim()" class="send" :aria-label="tr('停止')" :title="tr('停止')" :disabled="stopping" @click="stop"><Icon name="stop" /></button>
      <button v-else class="send" :aria-label="tr('发送')" :disabled="starting || !draft.trim()" @click="send"><Icon name="send" /></button>
    </div>
      <div v-if="store.usage && store.usage.warn && !store.usage.exhausted" class="hint">{{ tr('平台额度剩余 {0} token，', fmtTokens(store.usage.balance)) }}<RouterLink :to="{ name: 'usage' }">{{ tr('去充值') }}</RouterLink></div>
    </div>
    <PublishForm v-if="shareSrc" :key="shareSrc.id" :source="shareSrc" @close="shareSrc = null" @done="shareSrc = null" />
    <SkillDistill v-if="distill" :conversation-id="id" :message-id="distill.messageId" :draft="distill.draft" :card-index="distill.cardIndex ?? null" @card="replace" @close="distill = null" />
  </div>
</template>

<style scoped>
.round.sm { color:var(--text-2); }
@media (min-width:1200px) { .infob { display:none; } }
.ideas { display:flex; flex-direction:column; align-items:flex-start; gap:8px; margin-top:6px; }
.ideas button { text-align:left; padding:9px 14px; border-radius:14px; background:var(--surface); border:1px solid var(--line); color:var(--text-2); font-size:14px; }
.del.warn { width:auto; padding:0 12px; border-radius:12px; background:var(--danger-bg); color:var(--danger); font-size:13px; font-weight:600; }
.msgs { flex:1; overflow:auto; padding:18px 16px 24px; }
.wrap { max-width:760px; margin:0 auto; display:flex; flex-direction:column; gap:14px; }
.me-msg { align-self:flex-end; max-width:82%; background:var(--accent); color:var(--on-accent); padding:10px 14px; border-radius:18px 18px 6px 18px; white-space:pre-wrap; overflow-wrap:anywhere; }
.bot { display:flex; gap:10px; align-items:flex-start; }
.col { flex:1; min-width:0; display:flex; flex-direction:column; gap:6px; }
.txt { overflow-wrap:anywhere; }
.steps { display:flex; flex-wrap:wrap; gap:6px; }
.steps span { display:inline-flex; align-items:center; gap:5px; max-width:100%; font-size:12px; color:var(--text-2); background:var(--raise); border-radius:10px; padding:4px 9px; overflow-wrap:anywhere; }
details.steps { display:block; }
.steps summary { display:inline-flex; align-items:center; gap:5px; font-size:12px; color:var(--text-2); background:var(--raise); border-radius:10px; padding:4px 9px; cursor:pointer; list-style:none; }
.steps summary::-webkit-details-marker { display:none; }
details.steps span { margin:6px 6px 0 0; }
.steps .no { color:var(--text-3); }
.meta { font-size:11px; color:var(--text-3); display:flex; flex-wrap:wrap; align-items:center; gap:0 10px; }
.shr { display:inline-flex; gap:4px; align-items:center; font-size:12px; color:var(--text-2); min-height:28px; }
.notice { align-self:center; max-width:90%; text-align:center; font-size:12px; color:var(--text-3); background:var(--raise); padding:6px 12px; border-radius:12px; overflow-wrap:anywhere; }
.chead .pay { flex:none; }
.narrow { display:none; }
@media (max-width:480px) { .chead { gap:8px; } .chead .pay { display:none; } .narrow { display:inline; } }
.md :deep(p) { margin:0 0 8px; }
.md :deep(p:last-child) { margin-bottom:0; }
.md :deep(p.h) { font-weight:700; margin-top:6px; }
.md :deep(ul), .md :deep(ol) { padding-left:20px; margin:0 0 8px; }
.md :deep(code) { font-family:ui-monospace,Menlo,monospace; font-size:13px; background:var(--raise); padding:1px 5px; border-radius:6px; }
.md :deep(pre) { background:var(--raise); padding:12px; border-radius:12px; overflow-x:auto; margin:0 0 8px; }
.md :deep(pre code) { background:none; padding:0; }
.card { background:var(--surface); border:1px solid var(--line); border-radius:16px; padding:14px; }
.card .ch { font-size:12px; font-weight:600; margin-bottom:6px; }
.card p { font-size:14px; color:var(--text-2); overflow-wrap:anywhere; }
.errc { border-color:var(--danger); background:var(--danger-bg); }
.errc .ch { color:var(--danger); }
.ask { border-color:var(--warn); background:var(--warn-bg); }
.ask .ch { color:var(--warn); }
.acts { display:flex; gap:8px; margin-top:12px; flex-wrap:wrap; }
.acts .btn { text-decoration:none; }
.typing { display:inline-flex; gap:4px; padding:8px 0; }
.typing i { width:6px; height:6px; border-radius:50%; background:var(--text-3); animation:blink 1.2s infinite; }
.typing i:nth-child(2) { animation-delay:.2s; }
.typing i:nth-child(3) { animation-delay:.4s; }
@keyframes blink { 0%, 80%, 100% { opacity:.25; } 40% { opacity:1; } }
.composer { padding:10px 16px calc(20px + var(--sab)); }
.box { max-width:760px; margin:0 auto; display:flex; align-items:flex-end; gap:10px; background:var(--raise); border-radius:26px; padding:6px 6px 6px 18px; }
textarea { flex:1; min-width:0; background:none; border:0; outline:none; resize:none; font:inherit; color:var(--text); line-height:1.5; padding:8px 0; max-height:180px; }
textarea::placeholder { color:var(--text-3); }
.send { width:40px; height:40px; border-radius:50%; background:var(--accent); color:var(--on-accent); display:grid; place-items:center; flex:none; }
.hint { max-width:760px; margin:8px auto 0; font-size:12px; color:var(--warn); text-align:center; }
</style>
