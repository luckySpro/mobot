import { fmtTokens } from './store'
import { tr } from './i18n'
import type { Share } from './api/types/Share'

/** 每次更新一个人大约要花多少：付费订阅是定价，其余按出钱方式估算；还没运行过时不知道。 */
export function perHead(s: Share): number | null {
  if (s.pay_mode === 'paid') return s.mine ? 0 : s.price
  if (s.pay_mode === 'platform') return 0
  if (s.pay_mode === 'owner' && !s.mine) return 0
  if (s.avg_cost == null) return null
  if (s.pay_mode === 'owner') return s.avg_cost
  return Math.ceil(s.avg_cost / (s.subscribers + 1 + (s.subscribed || s.mine ? 0 : 1)))
}

export function costText(s: Share): string {
  if (s.pay_mode === 'paid') return tr('每次 {0} token', fmtTokens(s.price))
  const n = perHead(s)
  return n == null ? tr('平摊，还没运行过') : n === 0 ? tr('免费') : tr('约 {0} token/次', fmtTokens(n))
}

const mascots = ['yun', 'yin', 'ye', 'zi', 'mo']
/** 同一分类用同一个形象，扫一眼就能分出类别。 */
export const mascotOf = (category: string, all: string[]) => mascots[Math.max(0, all.indexOf(category)) % mascots.length]

/** 正文开头的纯文字，用在列表里。 */
export const plain = (md: string) =>
  md
    .replace(/```[^\n]*\n?/g, ' ')
    .replace(/\[([^\]\n]+)\]\([^)\s]*\)?/g, '$1')
    .replace(/^\s*(#{1,4}|[-*>]|\d+[.)])\s+/gm, '')
    .replace(/[*`|]+/g, '')
    .replace(/\s+/g, ' ')
    .trim()
