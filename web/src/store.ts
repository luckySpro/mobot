import { reactive } from 'vue'
import { get, post } from './api'
import type { Conversation } from './api/types/Conversation'
import type { UsageSummary } from './api/types/UsageSummary'

/** 会话列表与额度的共享状态，抽屉、列表和聊天页共用。 */
export const store = reactive({
  convs: [] as Conversation[],
  convsLoaded: false,
  usage: null as UsageSummary | null,
})

export async function loadConvs() {
  try {
    store.convs = await get<Conversation[]>('/conversations')
  } finally {
    store.convsLoaded = true
  }
}

export async function loadUsage() {
  try {
    store.usage = await get<UsageSummary>('/me/usage?limit=30')
  } catch {
    /* 抽屉里的额度卡片失败时不打断主流程 */
  }
}

export async function newConversation(): Promise<Conversation> {
  const c = await post<Conversation>('/conversations', {})
  store.convs.unshift(c)
  return c
}

export function fmtTokens(n: number): string {
  return n.toLocaleString('en-US')
}

export function relTime(iso: string): string {
  const d = new Date(iso)
  const now = new Date()
  if (d.toDateString() === now.toDateString()) return d.toLocaleTimeString('zh-CN', { hour: '2-digit', minute: '2-digit', hour12: false })
  const y = new Date(now)
  y.setDate(now.getDate() - 1)
  if (d.toDateString() === y.toDateString()) return '昨天'
  const days = (now.getTime() - d.getTime()) / 86400000
  if (days < 7) return ['星期日', '星期一', '星期二', '星期三', '星期四', '星期五', '星期六'][d.getDay()]
  return `${d.getMonth() + 1}月${d.getDate()}日`
}

/** 接口错误转成一句话（字段错误合并）。 */
export function errText(e: unknown, fallback = '操作失败'): string {
  const b = (e as { body?: { message?: string; details?: { message: string }[] } })?.body
  if (b?.details?.length) return b.details.map((d) => d.message).join('；')
  return b?.message || (e instanceof Error ? e.message : fallback)
}

export const statusText: Record<string, string> = {
  done: '完成', error: '失败', running: '运行中', retrying: '等待重试', skipped: '已跳过',
}
export const triggerText: Record<string, string> = {
  schedule: '定时', manual: '手动', retry: '重试', catchup: '补跑',
}
