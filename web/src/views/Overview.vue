<script setup lang="ts">
import { onMounted, ref, watch } from 'vue'
import Icon from '../components/Icon.vue'
import { get } from '../api'
import { fmtTokens } from '../store'
import { toast } from '../session'
import { t, tr } from '../i18n'
import type { UsageOverview } from '../api/types/UsageOverview'
import type { UsageRow } from '../api/types/UsageRow'
import type { Health } from '../api/types/Health'

const days = ref(30)
const data = ref<UsageOverview | null>(null)
async function load() {
  data.value = await get<UsageOverview>(`/admin/usage-overview?days=${days.value}`)
}
watch(days, () => load().catch(() => toast(tr('加载失败'))))
const health = ref<Health | null>(null)
onMounted(() => {
  load().catch(() => toast(tr('加载失败')))
  get<Health>('/health').then((h) => (health.value = h)).catch(() => {})
})
const max = (rows: UsageRow[]) => Math.max(1, ...rows.map((r) => r.tokens))
</script>

<template>
  <div class="page">
    <div class="chead">
      <RouterLink :to="{ name: 'home' }" class="round sm back" :aria-label="t('back')"><Icon name="back" /></RouterLink>
      <div class="t"><div class="n">{{ t('overview') }}</div><div class="s">{{ tr('所有用户的 token 用量与扣减（含自有 Key 的用量，不扣额度）') }}</div></div>
    </div>
    <div class="pbody"><div class="in">
      <div v-if="health" class="hl" :class="{ bad: health.status !== 'ok' }">
        <span class="dot" />
        <span>{{ health.status === 'ok' ? tr('服务正常') : tr('需要注意') }} {{ tr('· 调度器') }} {{ health.scheduler_age_secs == null ? tr('还没运行') : tr('{0} 秒前检查过', health.scheduler_age_secs) }} {{ tr('· 逾期任务') }} {{ health.overdue_tasks }} {{ tr('个') }}</span>
      </div>
      <div class="seg top">
        <button v-for="d in [1, 7, 30, 90]" :key="d" :class="{ on: days === d }" @click="days = d">{{ d === 1 ? tr('24 小时') : tr('{0} 天', d) }}</button>
      </div>
      <p v-if="!data" class="empty">{{ tr('加载中…') }}</p>
      <template v-else>
        <div class="tiles">
          <div class="tile"><span>{{ tr('总用量') }}</span><b>{{ fmtTokens(data.total_tokens) }}</b><small>token</small></div>
          <div class="tile"><span>{{ tr('扣减额度') }}</span><b>{{ fmtTokens(data.total_charged) }}</b><small>{{ tr('token，已乘模型倍率') }}</small></div>
          <div class="tile" data-pay="platform"><span>{{ tr('平台承担') }}</span><b class="pc">{{ fmtTokens(data.platform_paid) }}</b><small>{{ tr('共享运行') }}</small></div>
        </div>
        <template v-for="sec in [{ k: tr('按用户'), rows: data.by_user }, { k: tr('按模型'), rows: data.by_model }, { k: tr('按日期'), rows: data.by_day }]" :key="sec.k">
          <div class="gtitle">{{ sec.k }}</div>
          <div class="group">
            <div v-for="r in sec.rows" :key="r.key" class="bar-row">
              <div class="top2"><span class="name">{{ r.key }}</span><span class="num">{{ fmtTokens(r.tokens) }} {{ tr('· 扣') }} {{ fmtTokens(r.charged) }} · {{ r.calls }} {{ tr('次') }}</span></div>
              <div class="track"><i :style="{ width: (r.tokens / max(sec.rows)) * 100 + '%' }" /></div>
            </div>
            <p v-if="!sec.rows.length" class="empty">{{ tr('这段时间没有用量') }}</p>
          </div>
        </template>
      </template>
    </div></div>
  </div>
</template>

<style scoped>
.round.sm { color:var(--text-2); }
.top { margin-bottom:14px; }
.tiles { display:grid; grid-template-columns:repeat(3,minmax(0,1fr)); gap:10px; margin-bottom:16px; }
@media (max-width:520px) { .tiles { grid-template-columns:minmax(0,1fr); } }
.tile { background:var(--surface); border:1px solid var(--line); border-radius:16px; padding:14px; display:flex; flex-direction:column; gap:2px; min-width:0; }
.tile span { font-size:12px; color:var(--text-3); }
.tile b { font-size:22px; font-variant-numeric:tabular-nums; overflow-wrap:anywhere; }
.tile b.pc { color:var(--p); }
.tile small { font-size:11px; color:var(--text-3); }
.bar-row { padding:12px 14px; border-top:1px solid var(--line); }
.bar-row:first-child { border-top:0; }
.top2 { display:flex; flex-wrap:wrap; justify-content:space-between; gap:12px; font-size:13px; }
.name { min-width:0; overflow-wrap:anywhere; }
.num { color:var(--text-3); font-variant-numeric:tabular-nums; white-space:nowrap; }
.track { height:6px; border-radius:3px; background:var(--raise); margin-top:6px; overflow:hidden; }
.track i { display:block; height:100%; background:var(--accent); border-radius:3px; }
.hl { display:flex; gap:8px; align-items:center; font-size:13px; color:var(--text-2); background:var(--surface); border:1px solid var(--line); border-radius:12px; padding:10px 12px; margin-bottom:12px; }
.hl .dot { width:8px; height:8px; border-radius:50%; background:var(--accent); flex:none; }
.hl.bad .dot { background:var(--danger); }
</style>
