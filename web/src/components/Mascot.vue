<script setup lang="ts">
// 原创吉祥物：墨滴、云、印章、叶、梅、月。
const art: Record<string, string> = {
  mo: '<path d="M50 8C36 30 20 44 20 62a30 30 0 0 0 60 0C80 44 64 30 50 8z" fill="#2E5D4A"/><path d="M36 60q4 -5 8 0M56 60q4 -5 8 0" stroke="#F8F4ED" stroke-width="4" fill="none" stroke-linecap="round"/><path d="M45 72q5 4 10 0" stroke="#F8F4ED" stroke-width="3.5" fill="none" stroke-linecap="round"/><circle cx="34" cy="68" r="3" fill="#7BC092"/><circle cx="66" cy="68" r="3" fill="#7BC092"/>',
  yun: '<path d="M26 74a16 16 0 0 1-2-32 22 22 0 0 1 42-8 18 18 0 0 1 12 40z" fill="#E6F2FF"/><circle cx="42" cy="56" r="4" fill="#1A3E72"/><circle cx="60" cy="56" r="4" fill="#1A3E72"/><path d="M47 64q4 3 8 0" stroke="#1A3E72" stroke-width="3" fill="none" stroke-linecap="round"/><path d="M70 20l3 6 6 2-6 2-3 6-3-6-6-2 6-2z" fill="#F8C471"/>',
  yin: '<rect x="18" y="18" width="64" height="64" rx="14" fill="#C41E3A" transform="rotate(-6 50 50)"/><rect x="28" y="28" width="44" height="44" rx="6" fill="none" stroke="#F8F4ED" stroke-width="2.5" opacity=".5" transform="rotate(-6 50 50)"/><path d="M38 50h7M56 48h7" stroke="#F8F4ED" stroke-width="4.5" stroke-linecap="round"/>',
  ye: '<path d="M20 80C20 40 46 16 84 16c0 40-24 64-64 64z" fill="#C3B787"/><path d="M24 76 70 30" stroke="#806332" stroke-width="2.5" opacity=".5"/><circle cx="48" cy="44" r="4" fill="#3B3A3E"/><circle cx="62" cy="52" r="4" fill="#3B3A3E"/>',
  zi: '<g fill="#8E354A"><circle cx="50" cy="28" r="17"/><circle cx="72" cy="45" r="17"/><circle cx="63" cy="71" r="17"/><circle cx="37" cy="71" r="17"/><circle cx="28" cy="45" r="17"/></g><circle cx="50" cy="52" r="13" fill="#F7B7C5"/><circle cx="45" cy="51" r="2.6" fill="#310F1B"/><circle cx="55" cy="51" r="2.6" fill="#310F1B"/>',
  yue: '<circle cx="50" cy="52" r="33" fill="#F8C471"/><path d="M50 19a33 33 0 0 0 0 66 40 40 0 0 1 0-66z" fill="#E9AE50" opacity=".6"/><circle cx="46" cy="50" r="4" fill="#3B3A3E"/><circle cx="64" cy="50" r="4" fill="#3B3A3E"/><path d="M50 61q5 4 10 0" stroke="#3B3A3E" stroke-width="3" fill="none" stroke-linecap="round"/>',
}
defineProps<{ name: string; size?: number }>()
</script>

<template>
  <svg :width="size ?? 52" :height="size ?? 52" viewBox="0 0 100 100" aria-hidden="true" style="flex:none;display:block" v-html="art[name]" />
</template>
