<script setup lang="ts">
import { computed } from 'vue'
import { useRoute } from 'vue-router'
import Icon from '../components/Icon.vue'
import Mascot from '../components/Mascot.vue'
import Drawer from '../components/Drawer.vue'
import { session, toast } from '../session'

const route = useRoute()
// 手机单栏：首页显示会话列表，其他路由显示详情。
const detailOpen = computed(() => route.name !== 'home')
const initial = computed(() => (session.user?.display_name || session.user?.username || '?').slice(0, 1).toUpperCase())

// 1.0 还没有会话存储，先只放置顶的小墨。
const pins = [{ id: 'mo', name: '小墨', mascot: 'mo' }]
function soon() {
  toast('新建会话会在接入模型后开放')
}
</script>

<template>
  <div class="stage" :class="{ detail: detailOpen }">
    <section class="list">
      <div class="top">
        <button class="round me" aria-label="打开菜单" @click="session.drawer = true">{{ initial }}</button>
        <div class="search topsearch"><Icon name="search" :size="18" />搜索</div>
        <div class="tools">
          <button class="round grid" aria-label="更多功能" @click="session.drawer = true"><Icon name="grid" /></button>
          <button class="round" aria-label="新建会话" @click="soon"><Icon name="plus" /></button>
        </div>
      </div>
      <div class="pins">
        <RouterLink v-for="p in pins" :key="p.id" :to="{ name: 'chat', params: { id: p.id } }" class="pin">
          <Mascot :name="p.mascot" :size="84" />{{ p.name }}
        </RouterLink>
      </div>
      <div class="convs">
        <RouterLink :to="{ name: 'chat', params: { id: 'mo' } }" class="conv" :class="{ on: route.name === 'home' || route.params.id === 'mo' }">
          <Mascot name="mo" :size="52" />
          <div class="body">
            <div class="row1"><div class="name">小墨</div></div>
            <div class="last">你好，我是小墨。模型接入后就能和我聊天、布置定时任务了。</div>
          </div>
        </RouterLink>
      </div>
      <div class="dock">
        <button class="round" aria-label="更多功能" @click="session.drawer = true"><Icon name="grid" /></button>
        <div class="search"><Icon name="search" />搜索会话和结果</div>
      </div>
    </section>
    <section class="detail-pane"><RouterView /></section>
    <Drawer />
  </div>
</template>

<style scoped>
.stage { height:100%; display:grid; grid-template-columns:minmax(0,1fr); }
.list, .detail-pane { min-width:0; height:100%; display:flex; flex-direction:column; position:relative; }
.detail-pane { display:none; }
.stage.detail .list { display:none; }
.stage.detail .detail-pane { display:flex; }
@media (min-width:900px) {
  .stage { grid-template-columns:380px minmax(0,1fr); }
  .stage .list, .stage.detail .list { display:flex; border-right:1px solid var(--line); }
  .stage .detail-pane { display:flex; }
}
.top { display:flex; align-items:center; justify-content:space-between; gap:8px; padding:14px 18px 6px; }
.me { font-weight:600; }
.tools { display:flex; gap:8px; }
.search { flex:1; height:52px; border-radius:26px; background:var(--raise); display:flex; align-items:center; gap:10px; padding:0 18px; color:var(--text-3); }
.topsearch { display:none; }
.pins { display:flex; justify-content:center; gap:44px; padding:26px 0 22px; }
.pin { display:flex; flex-direction:column; align-items:center; gap:10px; color:var(--text-2); font-size:14px; text-decoration:none; }
.convs { flex:1; overflow:auto; padding:4px 0 100px; }
.conv { display:flex; gap:14px; align-items:center; padding:12px 18px; color:inherit; text-decoration:none; }
.conv .body { flex:1; min-width:0; }
.conv .name { font-weight:600; font-size:16px; }
.conv .last { color:var(--text-3); font-size:14px; white-space:nowrap; overflow:hidden; text-overflow:ellipsis; }
.dock { position:absolute; left:0; right:0; bottom:0; padding:12px 18px 22px; display:flex; gap:12px; background:linear-gradient(transparent,var(--bg) 35%); }
.dock .round { width:52px; height:52px; }
@media (max-width:899px) { .grid { display:none; } }
@media (min-width:900px) {
  .dock { display:none; }
  .topsearch { display:flex; height:40px; margin:0 4px; border-radius:20px; font-size:14px; padding:0 14px; }
  .top .round { width:40px; height:40px; }
  .pins { padding:18px 0 14px; }
  .convs { padding-bottom:16px; }
  .conv { margin:0 8px; border-radius:14px; }
  .conv.on { background:var(--raise); }
}
</style>
