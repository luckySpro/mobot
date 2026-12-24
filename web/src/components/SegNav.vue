<script setup lang="ts">
/** 同一入口下的并列页面，如 结果 / 定时任务。 */
defineProps<{ items: { name: string; label: string }[] }>()
</script>

<template>
  <nav class="segnav">
    <RouterLink v-for="i in items" :key="i.name" :to="{ name: i.name }" replace active-class="on">{{ i.label }}</RouterLink>
  </nav>
</template>

<style scoped>
.segnav { display:flex; background:var(--raise); border-radius:14px; padding:3px; margin-bottom:14px; }
.segnav a { flex:1; text-align:center; line-height:38px; border-radius:11px; font-size:14px; color:var(--text-2); text-decoration:none; }
.segnav a.on { background:var(--surface); color:var(--text); font-weight:600; }
</style>
