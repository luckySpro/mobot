<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import Chat from './Chat.vue'
import AssistantInfo from '../components/AssistantInfo.vue'
import Icon from '../components/Icon.vue'
import { post } from '../api'
import { errText, loadConvs, store, sysText } from '../store'
import { toast } from '../session'
import { t, tr } from '../i18n'
import type { Conversation } from '../api/types/Conversation'

/** 助手的对话；宽屏右侧是资料，窄屏的资料是单独一页（assistant-info）。 */
const route = useRoute()
const router = useRouter()
const id = Number(route.params.id)
const info = computed(() => route.name === 'assistant-info')
const a = computed(() => store.assistants.find((x) => x.id === id))
const topic = ref<number | null>(null)
const failed = ref('')

async function open() {
  failed.value = ''
  try {
    if (!info.value) topic.value = (await post<Conversation>(`/assistants/${id}/open`)).id
    await loadConvs()
  } catch (e) {
    failed.value = errText(e, tr('加载失败'))
  }
}
async function newTopic() {
  try {
    const c = await post<Conversation>('/conversations', { assistant_id: id, title: null })
    if (c.id === topic.value) toast(tr('已经是新话题了'))
    topic.value = c.id
    loadConvs().catch(() => {})
  } catch (e) {
    toast(errText(e, tr('新建话题失败')))
  }
}
onMounted(open)
</script>

<template>
  <div v-if="info" class="page">
    <div class="chead">
      <button class="round sm" :aria-label="t('back')" @click="router.replace({ name: 'assistant', params: { id } })"><Icon name="back" /></button>
      <div class="t"><div class="n">{{ a ? sysText(a.name) : '' }}</div></div>
    </div>
    <div class="scroll"><AssistantInfo v-if="a" :a="a" class="narrow" /><p v-else-if="failed" class="empty">{{ failed }}</p></div>
  </div>
  <div v-else class="split">
    <p v-if="failed" class="empty">{{ failed }}</p>
    <Chat v-else-if="topic && a" :key="topic" :conversation-id="topic" :assistant="a" class="main" @new-topic="newTopic" />
    <span v-else class="main" />
    <aside v-if="a" class="side"><AssistantInfo :a="a" /></aside>
  </div>
</template>

<style scoped>
.split { height:100%; display:flex; min-width:0; }
.main, .split > .empty { flex:1; min-width:0; }
.side { display:none; width:320px; flex:none; border-left:1px solid var(--line); overflow:auto; }
@media (min-width:1200px) { .side { display:block; } }
.scroll { flex:1; overflow:auto; }
.narrow { max-width:560px; margin:0 auto; }
</style>
