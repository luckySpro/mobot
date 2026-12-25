<script setup lang="ts">
import { onMounted, ref } from 'vue'
import SegNav from '../components/SegNav.vue'
import Icon from '../components/Icon.vue'
import { get } from '../api'
import Mascot from '../components/Mascot.vue'
import { relTime, schedText, statusText, store, sysText } from '../store'
import { toast } from '../session'
import { t, tr, locale } from '../i18n'
import type { Task } from '../api/types/Task'

const list = ref<Task[] | null>(null)
const ownerOf = (x: Task) => store.assistants.find((a) => a.id === x.assistant_id)
onMounted(async () => {
  try {
    list.value = await get<Task[]>('/tasks')
  } catch {
    list.value = []
    toast(tr('加载失败'))
  }
})
const ideas = [
  { title: tr('每日早报'), prompt: tr('整理过去 24 小时 AI 领域最重要的 10 条新闻，每条一句话说明为什么重要，附来源链接。'), time: '09:00', web: true },
  { title: tr('周报草稿'), prompt: tr('根据我这周在会话里提到的工作，起草一份简洁的周报：完成、进行中、下周计划、需要的支持。'), time: '17:00', web: false },
  { title: tr('汇率提醒'), prompt: tr('查询美元兑新台币的最新汇率，和昨天比较，低于 31 时在第一行写“提醒：已低于 31”。'), time: '10:00', web: true },
]
function ideaQuery(i: (typeof ideas)[number]) {
  return { title: i.title, prompt: i.prompt, time: i.time, web: i.web ? '1' : '' }
}
</script>

<template>
  <div class="page">
    <div class="chead">
      <div class="t"><div class="n">{{ t('tasks') }}</div><div class="s">{{ tr('到点自动运行，结果发到负责的助手那里') }}</div></div>
      <RouterLink :to="{ name: 'task', params: { id: 'new' } }" class="btn pri"><Icon name="plus" :size="18" />{{ tr('新建') }}</RouterLink>
    </div>
    <div class="pbody"><div class="in">
      <SegNav :items="[{ name: 'results', label: tr('结果') }, { name: 'tasks', label: t('tasks') }]" />
      <p v-if="!list" class="empty">{{ tr('加载中…') }}</p>
      <template v-else-if="list.length">
        <div class="group">
          <RouterLink v-for="x in list" :key="x.id" :to="{ name: 'task', params: { id: x.id } }" class="item link">
            <Mascot :name="ownerOf(x)?.avatar ?? 'mo'" :size="40" :style="{ opacity: x.enabled ? 1 : 0.5 }" />
            <div class="l">
              <div class="k">{{ x.title }} <span v-if="x.share_id" class="tag">{{ tr('已分享') }}</span> <span v-if="!x.enabled" class="tag">{{ tr('已暂停') }}</span></div>
              <div class="d"><template v-if="ownerOf(x)">{{ sysText(ownerOf(x)!.name) }} · </template>{{ schedText(x.schedule_text) }}<template v-if="x.skill_name">{{ ' ' }}{{ tr('· 技能') }} {{ x.skill_name }}</template><template v-if="x.use_web">{{ ' ' }}{{ tr('· 联网') }}</template>
                <template v-if="x.next_run_at">{{ ' ' }}{{ tr('· 下次') }} {{ new Date(x.next_run_at).toLocaleString(locale(), { timeZone: x.timezone, month: 'numeric', day: 'numeric', hour: '2-digit', minute: '2-digit', hourCycle: 'h23' }) }}</template></div>
            </div>
            <span v-if="x.last_status" class="status" :class="x.last_status">{{ statusText[x.last_status] ?? x.last_status }}<template v-if="x.last_run_at"> · {{ relTime(x.last_run_at) }}</template></span>
          </RouterLink>
        </div>
      </template>
      <div v-else class="none">
        <p class="big">{{ tr('还没有定时任务') }}</p>
        <p class="muted">{{ tr('定好时间和要做的事，助手会按时运行，把结果发到对话里。也可以分享到“发现”，让别人订阅。') }}</p>
      </div>
      <div class="gtitle">{{ tr('从这些开始') }}</div>
      <div class="ideas">
        <RouterLink v-for="i in ideas" :key="i.title" :to="{ name: 'task', params: { id: 'new' }, query: ideaQuery(i) }" class="idea">
          <b>{{ i.title }}</b><span>{{ tr('每天') }} {{ i.time }}{{ i.web ? tr(' · 联网') : '' }}</span><small>{{ i.prompt }}</small>
        </RouterLink>
      </div>
    </div></div>
  </div>
</template>

<style scoped>
.round.sm { color:var(--text-2); }
.link { color:inherit; text-decoration:none; }
.link:hover { background:var(--raise); }
.none { text-align:center; padding:36px 20px 28px; }
.none .big { font-weight:600; font-size:17px; margin-bottom:6px; }
.ideas { display:grid; grid-template-columns:repeat(3,minmax(0,1fr)); gap:10px; }
@media (max-width:640px) { .ideas { grid-template-columns:minmax(0,1fr); } }
.idea { display:flex; flex-direction:column; gap:4px; padding:14px; border-radius:16px; background:var(--surface); border:1px solid var(--line); color:inherit; text-decoration:none; min-width:0; }
.idea span { font-size:12px; color:var(--accent); }
.idea small { font-size:12px; color:var(--text-3); line-height:1.45; overflow-wrap:anywhere; }
</style>
