<script setup lang="ts">
import { onMounted, ref } from 'vue'
import Icon from '../components/Icon.vue'
import { del, get, HttpError } from '../api'
import { fmtTime, toast } from '../session'
import type { Device } from '../api/types/Device'

const list = ref<Device[]>([])
const loading = ref(true)
async function load() {
  loading.value = true
  try {
    list.value = await get<Device[]>('/me/devices')
  } catch (e) {
    toast(e instanceof HttpError ? e.message : '加载失败')
  } finally {
    loading.value = false
  }
}
async function revoke(d: Device) {
  try {
    await del(`/me/devices/${d.id}`)
    toast(`已让“${d.name}”退出登录`)
    await load()
  } catch (e) {
    toast(e instanceof HttpError ? e.message : '操作失败')
  }
}
onMounted(load)
</script>

<template>
  <div class="page">
    <div class="chead">
      <RouterLink :to="{ name: 'home' }" class="round sm back" aria-label="返回"><Icon name="back" /></RouterLink>
      <div class="t"><div class="n">我的设备</div><div class="s">登录过的设备，不认识的可以直接移除</div></div>
    </div>
    <div class="pbody"><div class="in">
      <p v-if="loading" class="empty">加载中…</p>
      <div v-else class="group">
        <div v-for="d in list" :key="d.id" class="item">
          <Icon name="phone" />
          <div class="l">
            <div class="k">{{ d.name }} <span v-if="d.current" class="tag">当前设备</span></div>
            <div class="d">登录于 {{ fmtTime(d.created_at) }} · 最近使用 {{ fmtTime(d.last_used_at) || '—' }} · {{ fmtTime(d.expires_at) }} 到期</div>
          </div>
          <button v-if="!d.current" class="btn sec" @click="revoke(d)">移除</button>
        </div>
      </div>
    </div></div>
  </div>
</template>

<style scoped>
.round.sm { color:var(--text-2); }
</style>
