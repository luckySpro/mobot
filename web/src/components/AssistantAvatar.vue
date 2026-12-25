<script setup lang="ts">
import { computed } from 'vue'
import Mascot from './Mascot.vue'
import { stateText } from '../store'
import type { Assistant } from '../api/types/Assistant'

/** 助手形象 + 状态角标：工作中是跳动的点，任务失败是感叹号。 */
const p = defineProps<{ a: Assistant; size?: number }>()
const label = computed(() => stateText(p.a))
</script>

<template>
  <span class="av">
    <Mascot :name="a.avatar" :size="size ?? 48" />
    <span v-if="a.state === 'working'" class="s work" role="img" :aria-label="label"><i /><i /><i /></span>
    <span v-else-if="a.state === 'failed'" class="s bad" role="img" :aria-label="label">!</span>
  </span>
</template>

<style scoped>
.av { position:relative; flex:none; }
.s { position:absolute; right:-3px; bottom:-3px; width:20px; height:20px; border-radius:50%; border:2px solid var(--bg); display:flex; align-items:center; justify-content:center; gap:2px; font-size:12px; font-weight:700; line-height:1; }
.work { background:var(--accent); }
.bad { background:var(--danger); color:var(--bg); }
.work i { width:3px; height:3px; border-radius:50%; background:var(--on-accent); animation:pulse 1.2s infinite; }
.work i:nth-child(2) { animation-delay:.2s; }
.work i:nth-child(3) { animation-delay:.4s; }
@keyframes pulse { 0%, 80%, 100% { opacity:.35; } 40% { opacity:1; } }
@media (prefers-reduced-motion:reduce) { .work i { animation:none; } }
</style>
