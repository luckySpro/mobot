<script setup lang="ts">
import { watch } from 'vue'
import { useRouter } from 'vue-router'
import Mascot from '../components/Mascot.vue'
import { store } from '../store'
import { tr } from '../i18n'

/** 首页：手机上只显示助手列表（在 Shell 里）；宽屏直接打开默认助手。 */
const router = useRouter()
watch(() => store.assistants.length, () => {
  const a = store.assistants.find((x) => x.is_primary)
  if (a && window.matchMedia('(min-width:900px)').matches) router.replace({ name: 'assistant', params: { id: a.id }, query: router.currentRoute.value.query })
}, { immediate: true })
</script>

<template>
  <div class="page w"><Mascot name="mo" :size="96" /><p class="muted">{{ tr('从左边选一个助手开始') }}</p></div>
</template>

<style scoped>
.w { align-items:center; justify-content:center; gap:14px; }
</style>
