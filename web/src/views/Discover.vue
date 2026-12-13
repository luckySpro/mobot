<script setup lang="ts">
import { computed } from 'vue'
import { useRouter } from 'vue-router'
import Icon from '../components/Icon.vue'
import Mascot from '../components/Mascot.vue'
import { session, toast } from '../session'

const router = useRouter()
const name = computed(() => session.user?.display_name || session.user?.username || '')
const greeting = computed(() => {
  const h = new Date().getHours()
  return h < 5 ? '夜深了' : h < 11 ? '早上好' : h < 13 ? '中午好' : h < 18 ? '下午好' : '晚上好'
})
// 试试这样说：模型接入后点一下就会带着这句话开新会话。
const ideas = [
  { mascot: 'yun', title: '每日早报', text: '每天 9 点整理 AI 新闻，挑 10 条发给我' },
  { mascot: 'yin', title: '汇率盯盘', text: '美元兑台币跌破 31 就提醒我' },
  { mascot: 'ye', title: '周报助手', text: '每周五下午帮我起草本周周报' },
  { mascot: 'zi', title: '论文速读', text: '每周一挑 3 篇新论文做摘要' },
]
function soon() {
  toast('新建助手会在接入模型后开放')
}
function useIdea(_text: string) {
  router.push({ name: 'chat', params: { id: 'mo' } })
}
</script>

<template>
  <div class="page disc">
    <div class="sky" aria-hidden="true">
      <svg viewBox="0 0 400 220" preserveAspectRatio="xMidYMax slice">
        <path class="m1" d="M0 170 L40 140 L75 158 L120 108 L170 150 L205 128 L250 160 L300 112 L345 150 L400 126 V220 H0Z" />
        <path class="m2" d="M0 196 L55 168 L110 186 L160 160 L215 188 L270 166 L330 190 L400 170 V220 H0Z" />
      </svg>
      <span class="moon" />
    </div>
    <div class="bar">
      <RouterLink :to="{ name: 'home' }" class="round sm back" aria-label="返回"><Icon name="back" /></RouterLink>
    </div>
    <div class="scroll">
      <header class="hello">
        <h1>{{ greeting }}，{{ name }}</h1>
        <p>今天想让谁帮你做点什么？</p>
      </header>
      <div class="pins">
        <RouterLink :to="{ name: 'chat', params: { id: 'mo' } }" class="pin">
          <span class="halo"><Mascot name="mo" :size="72" class="float" /></span>
          <span class="pname">小墨</span><span class="prole">通用助手</span>
        </RouterLink>
        <button class="pin" @click="soon">
          <span class="halo add"><Icon name="plus" :size="28" /></span>
          <span class="pname">新助手</span><span class="prole">定制一个</span>
        </button>
      </div>
      <div class="sect">试试这样说</div>
      <div class="ideas">
        <button v-for="i in ideas" :key="i.title" class="idea" @click="useIdea(i.text)">
          <Mascot :name="i.mascot" :size="34" />
          <span class="it">{{ i.title }}</span>
          <span class="ix">{{ i.text }}</span>
        </button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.disc { position:relative; overflow:hidden; }
.sky { position:absolute; inset:0 0 auto 0; height:300px; pointer-events:none; background:radial-gradient(120% 80% at 80% 0%, var(--accent-soft), transparent 70%); }
.sky svg { position:absolute; left:0; right:0; bottom:0; width:100%; height:150px; }
.sky .m1 { fill:var(--accent); opacity:.07; }
.sky .m2 { fill:var(--accent); opacity:.11; }
.sky::after { content:""; position:absolute; inset:auto 0 0 0; height:60px; background:linear-gradient(transparent,var(--bg)); }
.moon { position:absolute; top:62px; right:48px; width:46px; height:46px; border-radius:50%; background:radial-gradient(circle at 35% 35%, #FFFEF8, #F8C471 70%); opacity:.55; box-shadow:0 0 40px 8px rgba(248,196,113,.18); }
:root:not([data-theme="dark"]) .moon { background:radial-gradient(circle at 35% 35%, #fff, #EF82A0 75%); opacity:.35; }
.bar { position:relative; z-index:1; padding:12px 16px 0; height:54px; }
.round.sm { color:var(--text-2); }
.scroll { flex:1; overflow:auto; position:relative; z-index:1; padding-bottom:40px; }
.scroll > * { max-width:760px; margin-left:auto; margin-right:auto; }
.hello { padding:8px 22px 6px; }
.hello h1 { font-family:"Noto Serif SC","Songti SC","STSong",serif; font-size:28px; font-weight:700; letter-spacing:1px; line-height:1.25; }
.hello p { color:var(--text-3); margin-top:6px; }
.pins { display:flex; gap:14px; padding:22px 22px 8px; overflow-x:auto; scrollbar-width:none; }
.pin { flex:none; width:108px; display:flex; flex-direction:column; align-items:center; gap:2px; color:var(--text); text-decoration:none; padding:14px 0 12px; border-radius:22px; background:color-mix(in srgb, var(--surface) 70%, transparent); border:1px solid var(--line); backdrop-filter:blur(6px); }
.halo { width:84px; height:84px; border-radius:50%; display:grid; place-items:center; background:radial-gradient(circle, var(--accent-soft) 0%, transparent 70%); margin-bottom:6px; }
.halo.add { width:72px; height:72px; margin:6px 0 12px; border:1.5px dashed var(--text-3); color:var(--text-3); background:none; }
.pname { font-weight:600; font-size:15px; }
.prole { font-size:12px; color:var(--text-3); }
.float { animation:float 4s ease-in-out infinite; }
@keyframes float { 50% { transform:translateY(-4px); } }
@media (prefers-reduced-motion:reduce) { .float { animation:none; } }
.sect { font-size:13px; color:var(--text-3); padding:22px 22px 8px; letter-spacing:.5px; }
.ideas { display:grid; grid-template-columns:repeat(2,minmax(0,1fr)); gap:10px; padding:0 16px; }
.idea { text-align:left; display:flex; flex-direction:column; gap:4px; padding:14px; border-radius:18px; background:var(--surface); border:1px solid var(--line); min-width:0; }
.idea .it { font-weight:600; font-size:14px; margin-top:4px; }
.idea .ix { font-size:12px; color:var(--text-3); line-height:1.45; overflow-wrap:anywhere; }
@media (min-width:900px) { .ideas { grid-template-columns:repeat(4,minmax(0,1fr)); } }
</style>
