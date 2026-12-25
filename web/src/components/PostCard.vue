<script setup lang="ts">
import Icon from './Icon.vue'
import { relTime, sysText } from '../store'
import { plain } from '../share'
import { tr } from '../i18n'
import type { Post } from '../api/types/Post'

defineProps<{ p: Post }>()
const emit = defineEmits<{ save: [] }>()
</script>

<template>
  <article class="card post" :class="{ off: !p.enabled }">
    <RouterLink :to="{ name: 'post', params: { id: p.id } }" class="main">
      <div class="n">{{ p.title }}</div>
      <p>{{ p.description || plain(p.content) }}</p>
    </RouterLink>
    <footer>
      <span class="by">{{ p.owner }} · {{ sysText(p.category) }} · {{ relTime(p.created_at) }}</span>
      <span v-if="!p.enabled" class="tag">{{ tr('已下架') }}</span>
      <span v-else-if="p.share_id" class="tag">{{ tr('可订阅') }}</span>
      <button class="sv" :class="{ on: p.saved }" :aria-pressed="p.saved" :aria-label="p.saved ? tr('取消收藏') : tr('收藏')" @click="emit('save')"><Icon name="bookmark" :size="16" /><span v-if="p.saves">{{ p.saves }}</span></button>
    </footer>
  </article>
</template>

<style scoped>
.card { display:flex; flex-direction:column; gap:8px; padding:14px; border-radius:18px; background:var(--surface); border:1px solid var(--line); min-width:0; }
.card:hover { border-color:var(--accent); }
.off { opacity:.6; }
.main { flex:1; color:inherit; text-decoration:none; display:flex; flex-direction:column; gap:4px; }
.n { font-weight:600; overflow-wrap:anywhere; }
p { font-size:13px; color:var(--text-2); display:-webkit-box; -webkit-line-clamp:3; -webkit-box-orient:vertical; overflow:hidden; overflow-wrap:anywhere; }
footer { display:flex; align-items:center; gap:8px; }
.by { flex:1; min-width:0; font-size:12px; color:var(--text-3); overflow:hidden; text-overflow:ellipsis; white-space:nowrap; }
.sv { display:inline-flex; gap:4px; align-items:center; min-width:36px; height:36px; margin:-8px 0; justify-content:flex-end; color:var(--text-3); font-size:12px; }
.sv.on { color:var(--accent); }
.sv.on :deep(svg) { fill:currentColor; }
</style>
