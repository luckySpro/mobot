<script setup lang="ts">
import { t, tr } from '../i18n'
import { ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import Mascot from '../components/Mascot.vue'
import Icon from '../components/Icon.vue'
import { post, setToken, HttpError } from '../api'
import { session } from '../session'
import type { LoginResponse } from '../api/types/LoginResponse'

const route = useRoute()
const router = useRouter()
const username = ref('')
const password = ref('')
const remember = ref(true)
const show = ref(false)
const busy = ref(false)
const error = ref('')

function deviceName() {
  const ua = navigator.userAgent
  const os = /iPhone/.test(ua) ? 'iPhone' : /iPad/.test(ua) ? 'iPad' : /Android/.test(ua) ? 'Android'
    : /Mac/.test(ua) ? 'Mac' : /Windows/.test(ua) ? 'Windows' : /Linux/.test(ua) ? 'Linux' : tr('浏览器')
  return tr('{0} 网页版', os)
}

async function submit() {
  if (busy.value) return
  error.value = ''
  if (!username.value || !password.value) {
    error.value = tr('请输入用户名和密码')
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
    error.value = e instanceof HttpError ? e.message : tr('登录失败，请重试')
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <main class="login">
    <div class="scene" aria-hidden="true">
      <div class="glow" />
      <div class="moon" />
      <svg class="birds" viewBox="0 0 120 40"><path d="M4 20q6-6 12 0q6-6 12 0M44 10q4-4 8 0q4-4 8 0M78 24q5-5 10 0q5-5 10 0" /></svg>
      <svg class="hills" viewBox="0 0 1200 520" preserveAspectRatio="xMidYMax slice">
        <path class="h1" d="M0 300 C120 250 180 170 270 160 C360 150 380 240 470 230 C560 220 600 120 700 110 C800 100 830 210 930 200 C1030 190 1080 140 1200 150 V520 H0Z" />
        <path class="mist" d="M0 300 H1200 V340 H0Z" />
        <path class="h2" d="M0 380 C100 340 160 300 240 300 C330 300 360 350 450 345 C540 340 590 270 690 270 C790 270 820 340 910 335 C1000 330 1080 300 1200 310 V520 H0Z" />
        <path class="mist m2" d="M0 395 H1200 V430 H0Z" />
        <path class="h3" d="M0 450 C140 420 220 400 330 410 C440 420 520 450 640 440 C760 430 860 400 980 410 C1080 418 1140 430 1200 428 V520 H0Z" />
      </svg>
      <div class="mascots">
        <Mascot name="mo" :size="76" class="mo" />
        <Mascot name="yun" :size="58" class="yun" />
      </div>
    </div>

    <section class="panel">
      <div class="buddies" aria-hidden="true"><Mascot name="mo" :size="64" class="mo" /><Mascot name="yun" :size="48" class="yun" /></div>
      <div class="brand">
        <h1>mobot</h1>
        <p>{{ tr('交代一句，按时办妥') }}</p>
      </div>
      <form class="card" @submit.prevent="submit">
        <label class="input">
          <Icon name="users" :size="18" />
          <input v-model="username" :placeholder="t('username')" :aria-label="t('username')" autocomplete="username" autocapitalize="off" autofocus>
        </label>
        <label class="input">
          <Icon name="key" :size="18" />
          <input v-model="password" :type="show ? 'text' : 'password'" :placeholder="t('password')" :aria-label="t('password')" autocomplete="current-password">
          <button type="button" class="eye" :aria-label="show ? tr('隐藏密码') : tr('显示密码')" @click="show = !show"><Icon name="eye" :size="18" /></button>
        </label>
        <label class="chk"><input v-model="remember" type="checkbox"> {{ t('remember') }}</label>
        <p v-if="error" class="err" role="alert">{{ error }}</p>
        <button class="btn pri go" :disabled="busy">{{ busy ? '…' : t('login') }}</button>
        <p class="foot">{{ tr('账号由管理员创建，忘记密码请联系管理员重置') }}</p>
      </form>
    </section>
  </main>
</template>

<style scoped>
.login { position:relative; height:100%; overflow:auto; display:flex; flex-direction:column; justify-content:flex-end;
  --sky-1:#EEF4EE; --sky-2:#F8F4ED; --hill:#2E5D4A; --mist:#F8F4ED; --moon:#EF82A0; --bird:#3B3A3E;
  background:linear-gradient(180deg, var(--sky-1), var(--sky-2) 70%); }
:root[data-theme="dark"] .login { --sky-1:#0E1513; --sky-2:#141414; --hill:#7BC092; --mist:#141414; --moon:#F8C471; --bird:#A8A29A; }

.scene { position:absolute; inset:0; overflow:hidden; pointer-events:none; }
.glow { position:absolute; width:520px; height:520px; right:-160px; top:-160px; border-radius:50%; background:radial-gradient(circle, color-mix(in srgb, var(--moon) 28%, transparent), transparent 65%); }
.moon { position:absolute; right:56px; top:76px; width:64px; height:64px; border-radius:50%; background:radial-gradient(circle at 36% 34%, #FFFEF8 0%, var(--moon) 78%); opacity:.85; box-shadow:0 0 60px 10px color-mix(in srgb, var(--moon) 30%, transparent); }
.birds { position:absolute; left:14%; top:120px; width:110px; fill:none; stroke:var(--bird); stroke-width:1.6; stroke-linecap:round; opacity:.45; }
.hills { position:absolute; left:0; right:0; bottom:0; width:100%; height:72%; }
.h1 { fill:var(--hill); opacity:.10; }
.h2 { fill:var(--hill); opacity:.18; }
.h3 { fill:var(--hill); opacity:.22; }
.mist { fill:var(--mist); opacity:.55; filter:blur(10px); }
.mist.m2 { opacity:.45; }
.mascots { display:none; position:absolute; left:16vw; bottom:44%; align-items:flex-end; gap:10px; transform:scale(1.9); transform-origin:left bottom; }
.buddies { display:flex; justify-content:center; align-items:flex-end; gap:2px; margin-bottom:-6px; }
.mo { animation:bob 5s ease-in-out infinite; filter:drop-shadow(0 10px 18px rgba(0,0,0,.18)); }
.yun { margin-bottom:26px; animation:drift 7s ease-in-out infinite; }
@keyframes bob { 50% { transform:translateY(-6px); } }
@keyframes drift { 50% { transform:translate(8px,-4px); } }
@media (prefers-reduced-motion:reduce) { .mo, .yun { animation:none; } }

.panel { position:relative; z-index:1; padding:calc(18px + var(--sat)) 18px calc(28px + var(--sab)); margin-top:auto; display:flex; flex-direction:column; gap:18px; width:100%; max-width:440px; margin:0 auto; }
.brand { text-align:center; }
.brand h1 { font-family:"Noto Serif SC","Songti SC","STSong",Georgia,serif; font-size:40px; font-weight:700; letter-spacing:3px; color:var(--text); }
.brand p { color:var(--text-3); letter-spacing:4px; font-size:14px; margin-top:2px; }
.card { display:flex; flex-direction:column; gap:12px; padding:20px; border-radius:24px;
  background:color-mix(in srgb, var(--surface) 78%, transparent); border:1px solid color-mix(in srgb, var(--line) 80%, transparent);
  backdrop-filter:blur(18px) saturate(1.2); -webkit-backdrop-filter:blur(18px) saturate(1.2); box-shadow:0 20px 50px rgba(0,0,0,.18); }
.input { display:flex; align-items:center; gap:10px; height:50px; padding:0 14px; border-radius:14px; background:var(--raise); color:var(--text-3); border:1px solid transparent; }
.input:focus-within { border-color:var(--accent); color:var(--accent); }
.input input { flex:1; min-width:0; height:100%; background:none; border:0; outline:none; color:var(--text); font-size:16px; }
.input input::placeholder { color:var(--text-3); }
.eye { color:var(--text-3); display:grid; place-items:center; width:32px; height:32px; }
.chk { display:flex; align-items:center; gap:8px; font-size:14px; color:var(--text-2); }
.chk input { width:18px; height:18px; accent-color:var(--accent); }
.go { height:50px; font-size:16px; border-radius:14px; letter-spacing:4px; box-shadow:0 8px 20px color-mix(in srgb, var(--accent) 30%, transparent); }
.foot { font-size:12px; color:var(--text-3); text-align:center; }

@media (min-width:900px) and (max-width:1199px) { .mascots { left:7vw; transform:scale(1.3); } }
@media (min-width:900px) {
  .login { justify-content:center; }
  .panel { margin:0 12vw 0 auto; padding:0; }
  .mascots { display:flex; }
  .buddies { display:none; }
  .brand { text-align:left; }
}
</style>
