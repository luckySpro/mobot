<script setup lang="ts">
import { onMounted } from 'vue'
import { session } from './session'
import { reload, startVersionWatch, version } from './version'
import { t } from './i18n'

onMounted(startVersionWatch)
</script>

<template>
  <RouterView />
  <button v-if="version.available && !version.required" class="upd" @click="reload">{{ t('update_ready') }}</button>
  <div v-if="version.required" class="force" role="alertdialog" aria-modal="true" aria-labelledby="force-t">
    <div class="box">
      <p id="force-t">{{ t('update_required') }}</p>
      <small>{{ version.current }} → {{ version.server }}</small>
      <button class="btn pri" @click="reload">{{ t('reload') }}</button>
    </div>
  </div>
  <div v-if="session.toast" class="toast" role="status">{{ session.toast }}</div>
</template>

<style scoped>
.upd { position:fixed; top:10px; left:50%; transform:translateX(-50%); z-index:40; background:var(--accent); color:var(--on-accent); font-size:13px; font-weight:600; padding:8px 16px; border-radius:18px; box-shadow:0 4px 16px rgba(0,0,0,.18); }
.force { position:fixed; inset:0; z-index:100; background:var(--scrim); display:grid; place-items:center; padding:20px; }
.force .box { background:var(--surface); border-radius:20px; padding:22px; max-width:360px; display:flex; flex-direction:column; gap:10px; text-align:center; }
.force small { color:var(--text-3); }
</style>
