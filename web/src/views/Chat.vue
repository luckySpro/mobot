<script setup lang="ts">
import Icon from '../components/Icon.vue'
import Mascot from '../components/Mascot.vue'
import { session } from '../session'
</script>

<template>
  <div class="page">
    <div class="chead">
      <RouterLink :to="{ name: 'home' }" class="round sm back" aria-label="返回"><Icon name="back" /></RouterLink>
      <Mascot name="mo" :size="36" />
      <div class="t"><div class="n">小墨</div><div class="s">通用助手</div></div>
    </div>
    <div class="msgs">
      <div class="wrap">
        <div class="bot"><Mascot name="mo" :size="32" /><div class="txt">
          你好，{{ session.user?.display_name || session.user?.username }}。我是小墨。<br>
          现在服务端、账号和设置中心已经就绪，模型接入之后就能在这里聊天、布置每天定时跑的任务，结果也会直接发到这个会话里。
        </div></div>
      </div>
    </div>
    <div class="composer"><div class="box">
      <Icon name="plus" />
      <input class="ph" placeholder="模型接入后即可发送消息" disabled>
      <button class="send" aria-label="发送" disabled><Icon name="send" /></button>
    </div></div>
  </div>
</template>

<style scoped>
.round.sm { color:var(--text-2); }
.msgs { flex:1; overflow:auto; padding:18px 16px 24px; }
.wrap { max-width:760px; margin:0 auto; display:flex; flex-direction:column; gap:14px; }
.bot { display:flex; gap:10px; align-items:flex-start; }
.txt { flex:1; min-width:0; overflow-wrap:anywhere; }
.composer { padding:10px 16px 20px; }
.box { max-width:760px; margin:0 auto; display:flex; align-items:center; gap:10px; background:var(--raise); border-radius:26px; padding:6px 6px 6px 14px; color:var(--text-3); }
.ph { flex:1; min-width:0; background:none; border:0; outline:none; }
.send { width:40px; height:40px; border-radius:50%; background:var(--accent); color:var(--on-accent); display:grid; place-items:center; }
</style>
