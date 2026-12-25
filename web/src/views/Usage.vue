<script setup lang="ts">
import { tr } from '../i18n'
import { computed, onMounted, ref } from 'vue'
import Icon from '../components/Icon.vue'
import { get, post, HttpError } from '../api'
import { fmtTime, toast } from '../session'
import { fmtTokens, store, storeEpoch, sysText } from '../store'
import type { UsageSummary } from '../api/types/UsageSummary'
import type { LedgerEntry } from '../api/types/LedgerEntry'

const u = ref<UsageSummary | null>(null)
const code = ref('')
const busy = ref(false)
const err = ref('')

async function load() {
  const e = storeEpoch()
  u.value = await get<UsageSummary>('/me/usage?limit=100')
  if (e === storeEpoch()) store.usage = u.value
}

async function redeem() {
  err.value = ''
  if (!code.value.trim()) return
  busy.value = true
  try {
    const r = await post<{ amount: number; balance: number }>('/me/redeem', { code: code.value })
    toast(tr('兑换成功，增加 {0} token', fmtTokens(r.amount)))
    code.value = ''
    await load()
  } catch (e) {
    err.value = e instanceof HttpError ? e.message.replace(/^code：/, '') : tr('兑换失败')
  } finally {
    busy.value = false
  }
}

const ratio = computed(() => {
  if (!u.value || u.value.total_granted <= 0) return 0
  return Math.max(0, Math.min(1, u.value.balance / u.value.total_granted))
})

const kindText: Record<string, string> = { grant: tr('赠送'), usage: tr('使用'), topup: tr('充值'), redeem: tr('兑换'), adjust: tr('调整'), purchase: tr('订阅支出'), earn: tr('订阅收入') }
function title(e: LedgerEntry) {
  if (e.kind === 'usage') return e.model ?? tr('模型调用')
  return e.note ? sysText(e.note) : kindText[e.kind]
}
function sub(e: LedgerEntry) {
  const parts = [kindText[e.kind], fmtTime(e.created_at)]
  if (e.kind === 'usage') {
    parts.push(tr('输入 {0} · 输出 {1}', fmtTokens(e.input_tokens ?? 0), fmtTokens(e.output_tokens ?? 0)))
    if (e.multiplier && e.multiplier !== '1') parts.push(`×${e.multiplier}`)
    if (e.key_source === 'own') parts.push(tr('自有 Key'))
    if (e.estimated) parts.push(tr('估算'))
  }
  return parts.join(' · ')
}

onMounted(() => load().catch((e) => toast(e instanceof HttpError ? e.message : tr('加载失败'))))
</script>

<template>
  <div class="page">
    <div class="chead">
      <RouterLink :to="{ name: 'me' }" class="round sm" :aria-label="tr('返回')"><Icon name="back" /></RouterLink>
      <div class="t"><div class="n">{{ tr('用量与充值') }}</div><div class="s">{{ tr('额度以 token 计，每次调用按实际用量 × 模型倍率扣减') }}</div></div>
    </div>
    <div class="pbody"><div class="in">
      <p v-if="!u" class="empty">{{ tr('加载中…') }}</p>
      <template v-else>
        <div class="hero" :class="{ warn: u.warn, out: u.exhausted }">
          <div class="lbl">{{ tr('平台额度余额') }}</div>
          <div class="big">{{ fmtTokens(u.balance) }} <small>token</small></div>
          <div class="bar"><i :style="{ width: ratio * 100 + '%' }" /></div>
          <div class="row"><span>{{ tr('累计获得') }} {{ fmtTokens(u.total_granted) }}</span><span v-if="u.exhausted">{{ tr('已用完') }}</span><span v-else-if="u.warn">{{ tr('余额偏低') }}</span></div>
        </div>
        <div class="stats">
          <div><b>{{ fmtTokens(u.used_24h) }}</b><span>{{ tr('近 24 小时扣减') }}</span></div>
          <div><b>{{ fmtTokens(u.used_30d) }}</b><span>{{ tr('近 30 天扣减') }}</span></div>
          <div><b>{{ fmtTokens(u.own_tokens_30d) }}</b><span>{{ tr('自有 Key 用量') }}</span></div>
        </div>
        <div class="gtitle">{{ tr('兑换码') }}</div>
        <form class="group redeem" @submit.prevent="redeem">
          <input v-model="code" class="field" placeholder="XXXX-XXXX-XXXX-XXXX" :aria-label="tr('兑换码')" autocapitalize="characters" autocomplete="off">
          <button class="btn pri" :disabled="busy || !code.trim()">{{ tr('兑换') }}</button>
          <p v-if="err" class="err">{{ err }}</p>
          <p class="muted tip">{{ tr('兑换码向管理员获取。在线支付会在后续版本开放。') }}</p>
        </form>
        <div class="gtitle">{{ tr('明细') }}</div>
        <div class="group">
          <div v-for="e in u.recent" :key="e.id" class="item">
            <div class="l"><div class="k">{{ title(e) }}</div><div class="d">{{ sub(e) }}</div></div>
            <div class="delta" :class="{ plus: e.delta > 0, zero: e.delta === 0 }">{{ e.delta > 0 ? '+' : '' }}{{ fmtTokens(e.delta) }}</div>
          </div>
          <p v-if="!u.recent.length" class="empty">{{ tr('还没有记录') }}</p>
        </div>
      </template>
    </div></div>
  </div>
</template>

<style scoped>
.round.sm { color:var(--text-2); }
.hero { border-radius:20px; padding:18px; background:linear-gradient(135deg, var(--accent-soft), var(--surface)); border:1px solid var(--line); margin-bottom:12px; }
.hero.warn { background:linear-gradient(135deg, var(--warn-bg), var(--surface)); }
.hero.out { background:linear-gradient(135deg, var(--danger-bg), var(--surface)); }
.lbl { font-size:13px; color:var(--text-3); }
.big { font-size:34px; font-weight:700; font-variant-numeric:tabular-nums; margin:2px 0 10px; }
.big small { font-size:14px; color:var(--text-3); font-weight:400; }
.bar { height:8px; border-radius:4px; background:var(--line); overflow:hidden; }
.bar i { display:block; height:100%; background:var(--accent); border-radius:4px; }
.warn .bar i { background:var(--warn); }
.out .bar i { background:var(--danger); }
.row { display:flex; justify-content:space-between; font-size:12px; color:var(--text-3); margin-top:8px; }
.stats { display:grid; grid-template-columns:repeat(3,minmax(0,1fr)); gap:8px; margin-bottom:16px; }
.stats div { background:var(--surface); border:1px solid var(--line); border-radius:14px; padding:12px; display:flex; flex-direction:column; gap:2px; min-width:0; }
.stats b { font-size:17px; font-variant-numeric:tabular-nums; overflow:hidden; text-overflow:ellipsis; }
.stats span { font-size:12px; color:var(--text-3); }
.redeem { padding:14px; display:grid; grid-template-columns:minmax(0,1fr) auto; gap:10px; align-items:center; }
.redeem .field::placeholder { letter-spacing:0; }
.redeem .field { font-family:ui-monospace,Menlo,monospace; letter-spacing:1px; text-transform:uppercase; }
.redeem .err, .redeem .tip { grid-column:1 / -1; font-size:12px; }
.delta { font-variant-numeric:tabular-nums; font-weight:600; flex:none; color:var(--text-2); }
.delta.plus { color:var(--accent); }
.delta.zero { color:var(--text-3); font-weight:400; }
</style>
