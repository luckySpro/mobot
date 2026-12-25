<script setup lang="ts">
import { tr } from '../i18n'
import { onMounted, reactive, ref } from 'vue'
import SegNav from '../components/SegNav.vue'
import Icon from '../components/Icon.vue'
import { get, post, HttpError } from '../api'
import { fmtTime, toast } from '../session'
import { fmtTokens } from '../store'
import type { RedeemCode } from '../api/types/RedeemCode'

const list = ref<RedeemCode[]>([])
const fresh = ref<RedeemCode[]>([])
const form = reactive({ count: 5, amount: '', note: '', valid_days: '' })
const err = ref('')
const busy = ref(false)

async function load() {
  list.value = await get<RedeemCode[]>('/admin/redeem-codes')
}
async function create() {
  err.value = ''
  busy.value = true
  try {
    fresh.value = await post<RedeemCode[]>('/admin/redeem-codes', {
      count: Number(form.count),
      amount: form.amount ? Number(String(form.amount).replace(/[,\s]/g, '')) : null,
      note: form.note || null,
      valid_days: form.valid_days ? Number(form.valid_days) : null,
    })
    await load()
  } catch (e) {
    err.value = e instanceof HttpError ? e.body.details?.map((d) => d.message).join('；') || e.message : tr('生成失败')
  } finally {
    busy.value = false
  }
}
async function copyAll() {
  const text = fresh.value.map((c) => `${c.code}  ${fmtTokens(c.amount)} token`).join('\n')
  try {
    await navigator.clipboard.writeText(text)
    toast(tr('已复制 {0} 个兑换码', fresh.value.length))
  } catch {
    toast(tr('复制失败，请手动选中复制'))
  }
}
onMounted(() => load().catch(() => toast(tr('加载失败'))))
</script>

<template>
  <div class="page">
    <div class="chead">
      <RouterLink :to="{ name: 'me' }" class="round sm" :aria-label="tr('返回')"><Icon name="back" /></RouterLink>
      <div class="t"><div class="n">{{ tr('兑换码') }}</div><div class="s">{{ tr('生成后发给用户，在“用量与充值”里兑换成额度') }}</div></div>
    </div>
    <div class="pbody"><div class="in">
      <SegNav :items="[{ name: 'users', label: tr('用户') }, { name: 'codes', label: tr('兑换码') }]" />
      <form class="group pad" @submit.prevent="create">
        <div class="grid4">
          <label>{{ tr('数量') }}<input v-model="form.count" class="field" inputmode="numeric"></label>
          <label>{{ tr('面值（token）') }}<input v-model="form.amount" class="field" inputmode="numeric" :placeholder="tr('默认见设置中心')"></label>
          <label>{{ tr('有效天数') }}<input v-model="form.valid_days" class="field" inputmode="numeric" :placeholder="tr('不填不过期')"></label>
          <label>{{ tr('备注') }}<input v-model="form.note" class="field" :placeholder="tr('如 12 月活动')"></label>
        </div>
        <p v-if="err" class="err">{{ err }}</p>
        <div class="acts"><button class="btn pri" :disabled="busy">{{ tr('生成') }}</button></div>
      </form>
      <div v-if="fresh.length" class="group pad freshbox">
        <div class="fh"><b>{{ tr('新生成的') }} {{ fresh.length }} {{ tr('个兑换码') }}</b><button class="btn sec" @click="copyAll">{{ tr('全部复制') }}</button></div>
        <p class="muted tip">{{ tr('明文只显示这一次，离开页面后只能看到末四位。') }}</p>
        <pre>{{ fresh.map((c) => c.code).join('\n') }}</pre>
      </div>
      <div class="gtitle">{{ tr('全部兑换码') }}</div>
      <div class="group">
        <div v-for="c in list" :key="c.id" class="item">
          <div class="l">
            <div class="k mono">…{{ c.hint }} · {{ fmtTokens(c.amount) }} token <span v-if="c.used_by" class="tag">{{ tr('已被 {0} 兑换', c.used_by) }}</span><span v-else-if="c.expires_at && c.expires_at < new Date().toISOString()" class="tag">{{ tr('已过期') }}</span><span v-else class="tag ok">{{ tr('可用') }}</span></div>
            <div class="d">{{ c.note || tr('无备注') }} {{ tr('· 生成于') }} {{ fmtTime(c.created_at) }}<template v-if="c.expires_at"> · {{ fmtTime(c.expires_at) }} {{ tr('过期') }}</template><template v-if="c.used_at">{{ ' ' }}{{ tr('· 兑换于') }} {{ fmtTime(c.used_at) }}</template></div>
          </div>
        </div>
        <p v-if="!list.length" class="empty">{{ tr('还没有兑换码') }}</p>
      </div>
    </div></div>
  </div>
</template>

<style scoped>
.round.sm { color:var(--text-2); }
.pad { padding:14px; }
.grid4 { display:grid; grid-template-columns:repeat(4,minmax(0,1fr)); gap:10px; }
@media (max-width:640px) { .grid4 { grid-template-columns:repeat(2,minmax(0,1fr)); } }
label { display:flex; flex-direction:column; gap:6px; font-size:13px; color:var(--text-3); }
.field { color:var(--text); }
.acts { display:flex; justify-content:flex-end; margin-top:12px; }
.freshbox { border-color:var(--accent); }
.fh { display:flex; justify-content:space-between; align-items:center; gap:8px; }
.tip { font-size:12px; margin:6px 0; }
pre { font-family:ui-monospace,Menlo,monospace; font-size:14px; letter-spacing:1px; background:var(--raise); padding:12px; border-radius:12px; user-select:all; white-space:pre-wrap; }
.mono { font-variant-numeric:tabular-nums; }
.tag.ok { color:var(--accent); border-color:var(--accent); }
.err { margin-top:8px; }
</style>
