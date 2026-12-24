<script setup lang="ts">
import { tr } from '../i18n'
import { useRouter } from 'vue-router'
import Mascot from '../components/Mascot.vue'
import { newConversation, store } from '../store'
import { toast } from '../session'
import { HttpError } from '../api'

const router = useRouter()
const ideas = [
  { mascot: 'yun', text: tr('用三句话解释什么是大模型的上下文窗口') },
  { mascot: 'ye', text: tr('帮我把这周做的事整理成一份周报提纲') },
  { mascot: 'zi', text: tr('推荐 3 篇适合入门 AI Agent 的文章，并说明理由') },
]
async function start(q?: string) {
  try {
    const c = await newConversation()
    store.prefill = q ? { id: c.id, text: q } : null
    router.push({ name: 'chat', params: { id: c.id } })
  } catch (e) {
    toast(e instanceof HttpError ? e.message : tr('新建会话失败'))
  }
}
</script>

<template>
  <div class="page welcome">
    <div class="in">
      <Mascot name="mo" :size="96" />
      <h2>{{ tr('和小墨聊点什么') }}</h2>
      <p class="muted">{{ tr('从左边选一个会话，或者试试下面这些') }}</p>
      <div class="ideas">
        <button v-for="i in ideas" :key="i.text" class="idea" @click="start(i.text)"><Mascot :name="i.mascot" :size="28" /><span>{{ i.text }}</span></button>
      </div>
      <button class="btn pri" @click="start()">{{ tr('新建会话') }}</button>
    </div>
  </div>
</template>

<style scoped>
.welcome { display:grid; place-items:center; padding:24px; overflow:auto; }
.in { max-width:520px; width:100%; display:flex; flex-direction:column; align-items:center; gap:12px; text-align:center; }
h2 { font-family:"Noto Serif SC","Songti SC",serif; font-size:24px; margin-top:8px; }
.ideas { width:100%; display:flex; flex-direction:column; gap:8px; margin:12px 0; }
.idea { display:flex; gap:12px; align-items:center; text-align:left; padding:12px 14px; border-radius:16px; background:var(--surface); border:1px solid var(--line); color:var(--text-2); font-size:14px; }
.idea span { flex:1; min-width:0; }
</style>
