import { reactive } from 'vue'
import { get, post } from './api'
import { i18n, locale, tr } from './i18n'
import type { Conversation } from './api/types/Conversation'
import type { UsageSummary } from './api/types/UsageSummary'

/** 会话列表与额度的共享状态，抽屉、列表和聊天页共用。 */
export const store = reactive({
  convs: [] as Conversation[],
  convsLoaded: false,
  usage: null as UsageSummary | null,
  /** 从欢迎页带进某个新会话输入框的文字，只给对应会话用一次。 */
  prefill: null as { id: number; text: string } | null,
})

let epoch = 0
/** 每次退出或换账号加一；请求返回时若已变化，说明结果属于上一个账号，丢弃。 */
export const storeEpoch = () => epoch

export async function loadConvs() {
  const e = epoch
  try {
    const list = await get<Conversation[]>('/conversations')
    if (e === epoch) store.convs = list
  } finally {
    if (e === epoch) store.convsLoaded = true
  }
}

export async function loadUsage() {
  const e = epoch
  try {
    const u = await get<UsageSummary>('/me/usage?limit=30')
    if (e === epoch) store.usage = u
  } catch {
    /* 抽屉里的额度卡片失败时不打断主流程 */
  }
}

/** 退出或换账号时清空，避免下一个人看到上一个人的会话。 */
export function resetStore() {
  epoch++
  store.prefill = null
  store.convs = []
  store.convsLoaded = false
  store.usage = null
}

export async function newConversation(): Promise<Conversation> {
  const e = epoch
  const c = await post<Conversation>('/conversations', {})
  if (e === epoch) store.convs.unshift(c)
  return c
}

export function fmtTokens(n: number): string {
  return n.toLocaleString('en-US')
}

export function relTime(iso: string): string {
  const d = new Date(iso)
  const now = new Date()
  const loc = locale()
  if (d.toDateString() === now.toDateString()) return d.toLocaleTimeString(loc, { hour: '2-digit', minute: '2-digit', hourCycle: 'h23' })
  const y = new Date(now)
  y.setDate(now.getDate() - 1)
  if (d.toDateString() === y.toDateString()) return tr('昨天')
  const days = (now.getTime() - d.getTime()) / 86400000
  if (days < 7) return d.toLocaleDateString(loc, { weekday: 'long' })
  return d.toLocaleDateString(loc, { month: 'short', day: 'numeric' })
}

/** 接口错误转成一句话（字段错误合并）。 */
export function errText(e: unknown, fallback = tr('操作失败')): string {
  const b = (e as { body?: { message?: string; details?: { message: string }[] } })?.body
  if (b?.details?.length) return b.details.map((d) => d.message).join('；')
  return b?.message || (e instanceof Error ? e.message : fallback)
}

/** 词典在启动后才加载，所以按需翻译，不在模块加载时取值。 */
const lazy = (m: Record<string, string>) =>
  new Proxy(m, { get: (o, k: string) => (Object.prototype.hasOwnProperty.call(o, k) ? tr(o[k]) : undefined) }) as Record<string, string>

export const statusText = lazy({
  done: '完成', error: '失败', running: '运行中', retrying: '等待重试', skipped: '已跳过',
})
export const triggerText = lazy({
  schedule: '定时', manual: '手动', retry: '重试', catchup: '补跑',
})

/** 服务端写入的固定文字（默认会话名、赠送备注、内置分类），按界面语言显示；其他内容原样返回。 */
const sysWords = lazy({
  新会话: '新会话', 开户赠送: '开户赠送', '开户赠送（补发）': '开户赠送（补发）',
  资讯: '资讯', 金融: '金融', 学习: '学习', 开发: '开发', 工作: '工作', 生活: '生活',
})
export const sysText = (s: string): string => sysWords[s] ?? s

/** 服务端返回的定时规则是简体描述（见 crates/core/src/schedule.rs 的 describe），这里转成界面语言。 */
export function schedText(s: string | null | undefined): string {
  if (!s || i18n.lang === 'zh-CN') return s ?? ''
  const day: Record<string, string> = { 一: tr('周一'), 二: tr('周二'), 三: tr('周三'), 四: tr('周四'), 五: tr('周五'), 六: tr('周六'), 日: tr('周日') }
  let m: RegExpMatchArray | null
  if ((m = s.match(/^每天 (.+)$/))) return `${tr('每天')} ${m[1]}`
  if ((m = s.match(/^工作日 (.+)$/))) return `${tr('工作日')} ${m[1]}`
  if ((m = s.match(/^每周([一二三四五六日、]+) (.+)$/))) return `${m[1].split('、').map((d) => day[d]).join(', ')} ${m[2]}`
  if ((m = s.match(/^每 (\d+) 小时$/))) return tr('每 {0} 小时', m[1])
  if ((m = s.match(/^每 (\d+) 分钟$/))) return tr('每 {0} 分钟', m[1])
  if ((m = s.match(/^(.+) 一次$/))) return tr('{0} 一次', m[1])
  return s
}
