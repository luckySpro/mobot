import { apply, invoke, tr } from './i18n.js'
apply()
const $ = (id) => document.getElementById(id)
const fmt = (n) => (n > 1048576 ? (n / 1048576).toFixed(1) + ' MB' : Math.round(n / 1024) + ' KB')
let required = false

function render(s) {
  const p = s.policy || { version: '', minimum: '', notes: '' }
  required = s.status === 'required'
  $('title').textContent = tr(required ? 'mobot 需要升级' : 'mobot 有新版本')
  document.title = $('title').textContent
  if (required) $('msg').textContent = tr('当前版本 {0} 已停止支持，升级到 {1} 后才能继续使用。', s.current, p.version)
  else if (s.status === 'optional') $('msg').textContent = tr('新版本 {1} 可以安装，当前是 {0}。', s.current, p.version)
  else if (s.status === 'up_to_date') $('msg').textContent = tr('已是最新版本 {0}。', s.current)
  else $('msg').textContent = tr('暂时无法确认最新版本：{0}', s.error || '')
  $('notes').textContent = p.notes || ''
  $('notes').hidden = !p.notes
  $('install').hidden = !(s.can_install && (s.status === 'required' || s.status === 'optional'))
  $('later').hidden = required
  $('later').textContent = tr(s.status === 'optional' ? '稍后' : '关闭')
}

// 强制升级时 Esc、快捷键、拖放都不起作用，窗口本身也不能关闭。
for (const ev of ['keydown', 'dragover', 'drop', 'contextmenu']) {
  window.addEventListener(ev, (e) => { if (required || ev !== 'keydown') e.preventDefault() }, true)
}

render(await invoke('update_state'))
invoke('update_check').then(render).catch(() => {})
window.__TAURI__.event.listen('mobot://update', (e) => render(e.payload))

$('later').onclick = () => window.__TAURI__.window.getCurrentWindow().close()
$('dl').onclick = () => invoke('open_download_page')
$('install').onclick = async () => {
  $('install').disabled = true
  $('err').hidden = true
  $('prog').hidden = false
  let total = null
  const ch = new window.__TAURI__.core.Channel()
  ch.onmessage = (m) => {
    if (m.event === 'started') total = m.total
    if (m.event === 'chunk') $('prog').textContent = tr('正在下载… {0}', total ? `${fmt(m.downloaded)} / ${fmt(total)}` : fmt(m.downloaded))
    if (m.event === 'verifying') $('prog').textContent = tr('正在校验签名…')
    if (m.event === 'installing') $('prog').textContent = tr('正在安装，完成后会自动重启')
  }
  try {
    await invoke('update_install', { onEvent: ch })
  } catch (err) {
    $('prog').hidden = true
    $('err').textContent = tr('升级失败：{0}', String(err))
    $('err').hidden = false
    $('install').disabled = false
  }
}
