import { apply, invoke, tr } from './i18n.js'
apply()
const $ = (id) => document.getElementById(id)
const cfg = await invoke('get_config')
$('ver').textContent = tr('桌面端版本 {0}', cfg.version)
if (cfg.server) {
  $('url').value = cfg.server.replace(/\/$/, '')
  if (new URLSearchParams(location.search).has('change')) {
    $('cancel').hidden = false
    $('cancel').onclick = () => { location.href = cfg.server }
  }
}
$('f').onsubmit = async (e) => {
  e.preventDefault()
  $('err').hidden = true
  $('go').disabled = true
  $('go').textContent = tr('连接中…')
  try {
    const v = await invoke('set_server', { url: $('url').value })
    $('ok').textContent = tr('已连接，服务器版本 {0}', v)
    $('ok').hidden = false
  } catch (err) {
    $('err').textContent = String(err)
    $('err').hidden = false
  } finally {
    $('go').disabled = false
    $('go').textContent = tr('连接')
  }
}
