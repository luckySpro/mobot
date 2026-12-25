// 本地页面的四种语言。键是简体原文；跟随网页版保存的语言，没有就跟随系统。
const D = {
  'zh-TW': { '连接你的 mobot': '連線你的 mobot', '填写服务器地址，之后打开桌面端会直接进入。': '填寫伺服器位址，之後開啟桌面端會直接進入。', '服务器地址': '伺服器位址', '连接': '連線', '连接中…': '連線中…', '取消': '取消', '公网地址必须使用 https；本机和局域网地址可以用 http。': '公用網路位址必須使用 https；本機和區域網路位址可以用 http。', '已连接，服务器版本 {0}': '已連線，伺服器版本 {0}', '桌面端版本 {0}': '桌面端版本 {0}',
    'mobot 需要升级': 'mobot 需要升級', 'mobot 有新版本': 'mobot 有新版本', '当前版本 {0} 已停止支持，升级到 {1} 后才能继续使用。': '目前版本 {0} 已停止支援，升級到 {1} 後才能繼續使用。', '新版本 {1} 可以安装，当前是 {0}。': '新版本 {1} 可以安裝，目前是 {0}。', '已是最新版本 {0}。': '已是最新版本 {0}。', '暂时无法确认最新版本：{0}': '暫時無法確認最新版本：{0}', '立即升级': '立即升級', '前往下载页面': '前往下載頁面', '稍后': '稍後', '关闭': '關閉', '正在下载… {0}': '正在下載… {0}', '正在校验签名…': '正在驗證簽章…', '正在安装，完成后会自动重启': '正在安裝，完成後會自動重新啟動', '升级失败：{0}': '升級失敗：{0}', '你的对话和任务都保存在服务器上，升级不会丢失。': '你的對話和任務都儲存在伺服器上，升級不會遺失。', '检查更新': '檢查更新' },
  en: { '连接你的 mobot': 'Connect to your mobot', '填写服务器地址，之后打开桌面端会直接进入。': 'Enter your server address. Next time the app opens straight into it.', '服务器地址': 'Server address', '连接': 'Connect', '连接中…': 'Connecting…', '取消': 'Cancel', '公网地址必须使用 https；本机和局域网地址可以用 http。': 'Public addresses must use https; local and LAN addresses may use http.', '已连接，服务器版本 {0}': 'Connected, server version {0}', '桌面端版本 {0}': 'Desktop version {0}',
    'mobot 需要升级': 'mobot needs an update', 'mobot 有新版本': 'A new mobot is available', '当前版本 {0} 已停止支持，升级到 {1} 后才能继续使用。': 'Version {0} is no longer supported. Update to {1} to keep using mobot.', '新版本 {1} 可以安装，当前是 {0}。': 'Version {1} is ready to install. You have {0}.', '已是最新版本 {0}。': 'You have the latest version, {0}.', '暂时无法确认最新版本：{0}': "Couldn't check for updates: {0}", '立即升级': 'Update now', '前往下载页面': 'Open download page', '稍后': 'Later', '关闭': 'Close', '正在下载… {0}': 'Downloading… {0}', '正在校验签名…': 'Verifying signature…', '正在安装，完成后会自动重启': 'Installing. mobot restarts when done', '升级失败：{0}': 'Update failed: {0}', '你的对话和任务都保存在服务器上，升级不会丢失。': 'Your chats and tasks live on the server, so nothing is lost.', '检查更新': 'Check for updates' },
  ja: { '连接你的 mobot': 'mobot に接続', '填写服务器地址，之后打开桌面端会直接进入。': 'サーバーのアドレスを入力してください。次回からは直接開きます。', '服务器地址': 'サーバーのアドレス', '连接': '接続', '连接中…': '接続中…', '取消': 'キャンセル', '公网地址必须使用 https；本机和局域网地址可以用 http。': '公開アドレスは https が必要です。ローカルや LAN のアドレスは http も使えます。', '已连接，服务器版本 {0}': '接続しました（サーバー {0}）', '桌面端版本 {0}': 'デスクトップ版 {0}',
    'mobot 需要升级': 'mobot の更新が必要です', 'mobot 有新版本': 'mobot の新しいバージョン', '当前版本 {0} 已停止支持，升级到 {1} 后才能继续使用。': 'バージョン {0} はサポートが終了しました。{1} に更新すると引き続き使えます。', '新版本 {1} 可以安装，当前是 {0}。': '新しいバージョン {1} をインストールできます（現在 {0}）。', '已是最新版本 {0}。': '最新バージョン {0} です。', '暂时无法确认最新版本：{0}': '更新を確認できませんでした：{0}', '立即升级': '今すぐ更新', '前往下载页面': 'ダウンロードページを開く', '稍后': 'あとで', '关闭': '閉じる', '正在下载… {0}': 'ダウンロード中… {0}', '正在校验签名…': '署名を検証中…', '正在安装，完成后会自动重启': 'インストール中。完了すると再起動します', '升级失败：{0}': '更新に失敗しました：{0}', '你的对话和任务都保存在服务器上，升级不会丢失。': '会話とタスクはサーバーに保存されているので、更新しても失われません。', '检查更新': '更新を確認' },
}
function lang() {
  const n = (localStorage.getItem('mobot.lang') || navigator.language || 'zh-CN')
  if (/^zh-(TW|HK|MO|Hant)/i.test(n)) return 'zh-TW'
  if (n.startsWith('ja')) return 'ja'
  if (n.startsWith('en')) return 'en'
  return 'zh-CN'
}
const L = lang()
document.documentElement.lang = L
export function tr(zh, ...a) {
  const s = (D[L] && D[L][zh]) || zh
  return s.replace(/\{(\d+)\}/g, (_, i) => String(a[Number(i)] ?? ''))
}
export function apply() {
  document.querySelectorAll('[data-tr]').forEach((e) => { e.textContent = tr(e.dataset.tr || e.textContent.trim()) })
  document.querySelectorAll('[data-tr-ph]').forEach((e) => { e.placeholder = tr(e.dataset.trPh) })
}
export const invoke = (...a) => window.__TAURI__.core.invoke(...a)
