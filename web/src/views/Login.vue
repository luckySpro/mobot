<script setup lang="ts">
import { ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import Mascot from '../components/Mascot.vue'
import { post, setToken, HttpError } from '../api'
import { session } from '../session'
import type { LoginResponse } from '../api/types/LoginResponse'

const route = useRoute()
const router = useRouter()
const username = ref('')
const password = ref('')
const remember = ref(true)
const busy = ref(false)
const error = ref('')

function deviceName() {
  const ua = navigator.userAgent
  const os = /iPhone/.test(ua) ? 'iPhone' : /iPad/.test(ua) ? 'iPad' : /Android/.test(ua) ? 'Android'
    : /Mac/.test(ua) ? 'Mac' : /Windows/.test(ua) ? 'Windows' : /Linux/.test(ua) ? 'Linux' : '浏览器'
  return `${os} 网页版`
}

async function submit() {
  if (busy.value) return
  error.value = ''
  if (!username.value || !password.value) {
    error.value = '请输入用户名和密码'
    return
  }
  busy.value = true
  try {
    const r = await post<LoginResponse>('/auth/login', {
      username: username.value.trim(), password: password.value, remember: remember.value, device_name: deviceName(),
    })
    setToken(r.token)
    session.user = r.user
    const next = typeof route.query.next === 'string' && route.query.next.startsWith('/') ? route.query.next : '/'
    router.replace(next)
  } catch (e) {
    error.value = e instanceof HttpError ? e.message : '登录失败，请重试'
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <main class="login">
    <form class="card" @submit.prevent="submit">
      <div class="hero"><Mascot name="mo" :size="88" /><Mascot name="yun" :size="64" class="b" /></div>
      <h1>mobot</h1>
      <p class="muted sub">你的定时 AI 助手</p>
      <label>用户名<input v-model="username" class="field" autocomplete="username" autocapitalize="off" autofocus /></label>
      <label>密码<input v-model="password" class="field" type="password" autocomplete="current-password" /></label>
      <label class="chk"><input v-model="remember" type="checkbox" /> 在这台设备上保持登录</label>
      <p v-if="error" class="err" role="alert">{{ error }}</p>
      <button class="btn pri big" :disabled="busy">{{ busy ? '登录中…' : '登录' }}</button>
      <p class="muted foot">账号由管理员创建。忘记密码请联系管理员重置。</p>
    </form>
  </main>
</template>

<style scoped>
.login { height:100%; overflow:auto; display:grid; place-items:center; padding:24px 16px; }
.card { width:min(380px,100%); display:flex; flex-direction:column; gap:14px; }
.hero { display:flex; justify-content:center; align-items:flex-end; margin-bottom:4px; }
.hero .b { margin-left:-14px; }
h1 { text-align:center; font-size:26px; letter-spacing:1px; }
.sub { text-align:center; margin-top:-10px; margin-bottom:8px; }
label { display:flex; flex-direction:column; gap:6px; font-size:13px; color:var(--text-3); }
.field { height:46px; font-size:15px; color:var(--text); }
.chk { flex-direction:row; align-items:center; gap:8px; font-size:14px; color:var(--text-2); }
.chk input { width:18px; height:18px; accent-color:var(--accent); }
.big { height:46px; font-size:16px; border-radius:14px; }
.foot { font-size:12px; text-align:center; }
</style>
