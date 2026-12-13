import { reactive } from 'vue'

/** 界面语言：简体、繁体、英文、日文。先覆盖导航与通用按钮，页面正文逐步补齐。 */
export type Lang = 'zh-CN' | 'zh-TW' | 'en' | 'ja'
const KEY = 'mobot.lang'

function detect(): Lang {
  const saved = localStorage.getItem(KEY) as Lang | null
  if (saved && ['zh-CN', 'zh-TW', 'en', 'ja'].includes(saved)) return saved
  const n = navigator.language || 'zh-CN'
  if (/^zh-(TW|HK|MO|Hant)/i.test(n)) return 'zh-TW'
  if (n.startsWith('zh')) return 'zh-CN'
  if (n.startsWith('ja')) return 'ja'
  if (n.startsWith('en')) return 'en'
  return 'zh-CN'
}

export const i18n = reactive({ lang: detect() })
export const LANGS: { id: Lang; label: string }[] = [
  { id: 'zh-CN', label: '简体中文' },
  { id: 'zh-TW', label: '繁體中文' },
  { id: 'en', label: 'English' },
  { id: 'ja', label: '日本語' },
]

export function setLang(l: Lang) {
  i18n.lang = l
  localStorage.setItem(KEY, l)
  document.documentElement.lang = l
}

const D: Record<string, [string, string, string, string]> = {
  discover: ['发现', '發現', 'Discover', '発見'],
  tasks: ['定时任务', '定時任務', 'Scheduled tasks', '定期タスク'],
  results: ['结果库', '結果庫', 'Results', '結果'],
  skills: ['技能', '技能', 'Skills', 'スキル'],
  credentials: ['凭证与联网', '憑證與連網', 'Credentials & web', '認証情報とWeb'],
  usage: ['用量与充值', '用量與儲值', 'Usage & top-up', '使用量とチャージ'],
  keys: ['模型与密钥', '模型與金鑰', 'Models & keys', 'モデルとキー'],
  settings: ['设置中心', '設定中心', 'Settings', '設定'],
  users: ['用户管理', '使用者管理', 'Users', 'ユーザー'],
  codes: ['兑换码', '兌換碼', 'Redeem codes', '引換コード'],
  overview: ['用量总览', '用量總覽', 'Usage overview', '使用量の概要'],
  devices: ['我的设备', '我的裝置', 'My devices', 'デバイス'],
  appearance: ['外观', '外觀', 'Appearance', '外観'],
  dark: ['深色', '深色', 'Dark', 'ダーク'],
  light: ['浅色', '淺色', 'Light', 'ライト'],
  language: ['语言', '語言', 'Language', '言語'],
  signout: ['退出登录', '登出', 'Sign out', 'ログアウト'],
  admin: ['管理员', '管理員', 'Admin', '管理者'],
  member: ['成员', '成員', 'Member', 'メンバー'],
  quota: ['平台额度', '平台額度', 'Platform quota', 'プラットフォーム枠'],
  topup: ['充值或兑换', '儲值或兌換', 'Top up or redeem', 'チャージ・引換'],
  exhausted: ['已用完', '已用完', 'Used up', '使い切り'],
  low: ['余额偏低', '餘額偏低', 'Running low', '残りわずか'],
  search: ['搜索', '搜尋', 'Search', '検索'],
  newchat: ['新建会话', '新增對話', 'New chat', '新しい会話'],
  send: ['发消息给小墨', '傳訊息給小墨', 'Message Mo', '小墨にメッセージ'],
  save: ['保存', '儲存', 'Save', '保存'],
  cancel: ['取消', '取消', 'Cancel', 'キャンセル'],
  delete: ['删除', '刪除', 'Delete', '削除'],
  back: ['返回', '返回', 'Back', '戻る'],
  login: ['登录', '登入', 'Sign in', 'ログイン'],
  username: ['用户名', '使用者名稱', 'Username', 'ユーザー名'],
  password: ['密码', '密碼', 'Password', 'パスワード'],
  remember: ['记住这台设备', '記住這台裝置', 'Remember this device', 'このデバイスを記憶'],
  pay_split: ['订阅者平摊', '訂閱者平攤', 'Split by subscribers', '購読者で分担'],
  pay_owner: ['分享者承担', '分享者承擔', 'Paid by sharer', '共有者が負担'],
  pay_platform: ['平台承担', '平台承擔', 'Paid by platform', 'プラットフォーム負担'],
  update_ready: ['有新版本，点此刷新', '有新版本，點此重新整理', 'New version available — tap to reload', '新しいバージョンがあります。タップして再読み込み'],
  update_required: ['当前页面版本过旧，需要刷新后才能继续使用', '目前頁面版本過舊，需要重新整理後才能繼續使用', 'This page is out of date and must be reloaded', 'このページは古いため、再読み込みが必要です'],
  reload: ['立即刷新', '立即重新整理', 'Reload now', '今すぐ再読み込み'],
}

export function t(key: string): string {
  const row = D[key]
  if (!row) return key
  const i = ['zh-CN', 'zh-TW', 'en', 'ja'].indexOf(i18n.lang)
  return row[i < 0 ? 0 : i]
}

export const payLabel = (m: string | null | undefined) => t(`pay_${m ?? 'split'}`)
