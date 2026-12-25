<script setup lang="ts">
import Mascot from './Mascot.vue'
import { schedText, sysText } from '../store'
import { costText, mascotOf } from '../share'
import { tr } from '../i18n'
import type { Share } from '../api/types/Share'

defineProps<{ s: Share; cats: string[] }>()
</script>

<template>
  <RouterLink :to="{ name: 'share', params: { id: s.id } }" class="card share" :class="{ off: !s.enabled }">
    <Mascot :name="mascotOf(s.category, cats)" :size="44" />
    <div class="t">
      <div class="n">{{ s.title }}</div>
      <p v-if="s.description">{{ s.description }}</p>
      <div class="m">
        <span>{{ schedText(s.schedule_text) }}</span><span :class="{ free: costText(s) === tr('免费') }">{{ costText(s) }}</span><span v-if="s.subscribers">{{ tr('{0} 人订阅', s.subscribers) }}</span>
      </div>
      <div class="by">{{ s.owner }} · {{ sysText(s.category) }}</div>
    </div>
    <span v-if="!s.enabled" class="tag">{{ tr('已下架') }}</span>
    <span v-else-if="s.needs_accept" class="tag ask">{{ tr('待确认') }}</span>
    <span v-else-if="s.mine || s.subscribed" class="tag">{{ s.mine ? tr('我的') : tr('已订阅') }}</span>
  </RouterLink>
</template>

<style scoped>
.card { display:flex; gap:12px; align-items:flex-start; padding:14px; border-radius:18px; background:var(--surface); border:1px solid var(--line); color:inherit; text-decoration:none; min-width:0; }
.card:hover { border-color:var(--accent); }
.off { opacity:.6; }
.t { flex:1; min-width:0; display:flex; flex-direction:column; gap:4px; }
.n { font-weight:600; overflow-wrap:anywhere; }
p { font-size:13px; color:var(--text-2); display:-webkit-box; -webkit-line-clamp:2; -webkit-box-orient:vertical; overflow:hidden; overflow-wrap:anywhere; }
.m { display:flex; flex-wrap:wrap; gap:2px 10px; font-size:12px; color:var(--text-2); }
.free { color:var(--accent); font-weight:600; }
.by { font-size:12px; color:var(--text-3); }
.ask { color:var(--warn); border-color:var(--warn); }
</style>
