<script setup lang="ts">
import { session } from './session'
</script>

<template>
  <RouterView />
  <div v-if="session.toast" class="toast" role="status">{{ session.toast }}</div>
</template>
