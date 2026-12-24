<script setup lang="ts">
import { tr } from '../i18n'
import { onMounted, reactive, ref } from 'vue'
import SegNav from '../components/SegNav.vue'
import Icon from '../components/Icon.vue'
import { get, patch, post, HttpError } from '../api'
import { fmtTime, session, toast } from '../session'
import type { User } from '../api/types/User'
import type { Role } from '../api/types/Role'
import type { UserQuota } from '../api/types/UserQuota'
import { fmtTokens } from '../store'

const list = ref<User[]>([])
const quotas = ref<Record<number, UserQuota>>({})
const adj = reactive({ amount: '', note: '' })
const loading = ref(true)
const creating = ref(false)
const editing = ref<number | null>(null)
const busy = ref(false)
const err = ref('')
const form = reactive({ username: '', display_name: '', password: '', role: 'member' as Role })
const edit = reactive({ display_name: '', role: 'member' as Role, password: '' })

async function load() {
  loading.value = true
  try {
    list.value = await get<User[]>('/admin/users')
    const qs = await get<UserQuota[]>('/admin/quotas')
    quotas.value = Object.fromEntries(qs.map((q) => [q.user_id, q]))
  } catch (e) {
    toast(e instanceof HttpError ? e.message : tr('加载失败'))
  } finally {
    loading.value = false
  }
}

function msg(e: unknown) {
  if (e instanceof HttpError) return e.body.details?.map((d) => d.message).join('；') || e.message
  return tr('操作失败')
}

async function create() {
  err.value = ''
  busy.value = true
  try {
    await post('/admin/users', { username: form.username.trim(), display_name: form.display_name.trim() || null, password: form.password, role: form.role })
    toast(tr('已创建用户 {0}，把用户名和密码发给对方即可登录', form.username))
    Object.assign(form, { username: '', display_name: '', password: '', role: 'member' })
    creating.value = false
    await load()
  } catch (e) {
    err.value = msg(e)
  } finally {
    busy.value = false
  }
}

function open(u: User) {
  err.value = ''
  if (editing.value === u.id) {
    editing.value = null
    return
  }
  editing.value = u.id
  Object.assign(edit, { display_name: u.display_name, role: u.role, password: '' })
  // 额度输入框共用一份状态，换人时清空，避免把上一个人的数字加给下一个人。
  Object.assign(adj, { amount: '', note: '' })
}

async function save(u: User) {
  err.value = ''
  busy.value = true
  try {
    await patch(`/admin/users/${u.id}`, {
      display_name: edit.display_name.trim() !== u.display_name ? edit.display_name.trim() : null,
      role: edit.role !== u.role ? edit.role : null,
      disabled: null,
      password: edit.password || null,
    })
    toast(edit.password ? tr('已保存，新密码生效，对方需要重新登录') : tr('已保存'))
    editing.value = null
    await load()
  } catch (e) {
    err.value = msg(e)
  } finally {
    busy.value = false
  }
}

async function toggle(u: User) {
  try {
    await patch(`/admin/users/${u.id}`, { display_name: null, role: null, disabled: !u.disabled, password: null })
    toast(u.disabled ? tr('已启用 {0}', u.username) : tr('已停用 {0}，其所有设备已退出登录', u.username))
    await load()
  } catch (e) {
    toast(msg(e))
  }
}

async function adjust(u: User) {
  err.value = ''
  const amount = Number(String(adj.amount).replace(/[,\s]/g, ''))
  if (!Number.isInteger(amount) || amount === 0) {
    err.value = tr('请输入非零整数，负数表示扣减')
    return
  }
  try {
    const r = await post<{ balance: number }>(`/admin/users/${u.id}/quota`, { amount, note: adj.note || null })
    toast(tr('{0} {1} token，余额 {2}', amount > 0 ? tr('已加') : tr('已扣'), fmtTokens(Math.abs(amount)), fmtTokens(r.balance)))
    Object.assign(adj, { amount: '', note: '' })
    await load()
  } catch (e) {
    err.value = msg(e)
  }
}

onMounted(load)
</script>

<template>
  <div class="page">
    <div class="chead">
      <RouterLink :to="{ name: 'me' }" class="round sm" :aria-label="tr('返回')"><Icon name="back" /></RouterLink>
      <div class="t"><div class="n">{{ tr('用户管理') }}</div><div class="s">{{ list.length }} {{ tr('个账号 · 新用户默认获得赠送额度') }}</div></div>
      <button class="btn pri" @click="creating = !creating; err = ''"><Icon name="plus" :size="18" />{{ tr('新建') }}</button>
    </div>
    <div class="pbody"><div class="in">
      <SegNav :items="[{ name: 'users', label: tr('用户') }, { name: 'codes', label: tr('兑换码') }]" />
      <form v-if="creating" class="group pad" @submit.prevent="create">
        <div class="grid2">
          <label>{{ tr('用户名') }}<input v-model="form.username" class="field" :placeholder="tr('3–32 位小写字母、数字、- 或 _')" autocomplete="off" autocapitalize="off"></label>
          <label>{{ tr('显示名') }}<input v-model="form.display_name" class="field" :placeholder="tr('可选')"></label>
          <label>{{ tr('初始密码') }}<input v-model="form.password" class="field" type="text" autocomplete="new-password" :placeholder="tr('至少 8 位')"></label>
          <label>{{ tr('角色') }}<select v-model="form.role" class="field"><option value="member">{{ tr('成员') }}</option><option value="admin">{{ tr('管理员') }}</option></select></label>
        </div>
        <p v-if="err" class="err">{{ err }}</p>
        <div class="acts"><button type="button" class="btn sec" @click="creating = false">{{ tr('取消') }}</button><button class="btn pri" :disabled="busy">{{ tr('创建') }}</button></div>
      </form>
      <p v-if="loading" class="empty">{{ tr('加载中…') }}</p>
      <div v-else class="group">
        <template v-for="u in list" :key="u.id">
          <div class="item" :class="{ off: u.disabled }">
            <div class="round av">{{ (u.display_name || u.username).slice(0, 1).toUpperCase() }}</div>
            <div class="l">
              <div class="k">{{ u.display_name || u.username }}
                <span class="tag">{{ u.role === 'admin' ? tr('管理员') : tr('成员') }}</span>
                <span v-if="u.disabled" class="tag warn">{{ tr('已停用') }}</span>
                <span v-if="u.id === session.user?.id" class="tag">{{ tr('我') }}</span>
              </div>
              <div class="d">@{{ u.username }} {{ tr('· 余额') }} {{ fmtTokens(quotas[u.id]?.balance ?? 0) }} {{ tr('· 近 30 天') }} {{ fmtTokens(quotas[u.id]?.used_30d ?? 0) }}</div>
            </div>
            <button class="btn sec" @click="open(u)">{{ editing === u.id ? tr('收起') : tr('编辑') }}</button>
          </div>
          <form v-if="editing === u.id" class="editor" @submit.prevent="save(u)">
            <div class="grid2">
              <label>{{ tr('显示名') }}<input v-model="edit.display_name" class="field"></label>
              <label>{{ tr('角色') }}<select v-model="edit.role" class="field" :disabled="u.id === session.user?.id"><option value="member">{{ tr('成员') }}</option><option value="admin">{{ tr('管理员') }}</option></select></label>
              <label class="span">{{ tr('重置密码') }}<input v-model="edit.password" class="field" type="text" autocomplete="new-password" :placeholder="tr('留空不修改')"></label>
              <label>{{ tr('调整额度（token）') }}<input v-model="adj.amount" class="field" inputmode="numeric" :placeholder="tr('如 500000，负数为扣减')"></label>
              <label>{{ tr('额度备注') }}<div class="inl"><input v-model="adj.note" class="field" :placeholder="tr('可选')"><button type="button" class="btn sec" @click="adjust(u)">{{ tr('调整') }}</button></div></label>
            </div>
            <p v-if="err" class="err">{{ err }}</p>
            <div class="acts">
              <button v-if="u.id !== session.user?.id" type="button" class="btn" :class="u.disabled ? 'sec' : 'danger'" @click="toggle(u)">{{ u.disabled ? tr('启用账号') : tr('停用账号') }}</button>
              <span class="sp" />
              <button class="btn pri" :disabled="busy">{{ tr('保存') }}</button>
            </div>
          </form>
        </template>
      </div>
    </div></div>
  </div>
</template>

<style scoped>
.round.sm { color:var(--text-2); }
.pad { padding:14px; }
.grid2 { display:grid; grid-template-columns:repeat(2,minmax(0,1fr)); gap:12px; }
@media (max-width:520px) { .grid2 { grid-template-columns:minmax(0,1fr); } }
.span { grid-column:1 / -1; }
.inl { display:flex; gap:8px; }
.inl .field { flex:1; min-width:0; }
label { display:flex; flex-direction:column; gap:6px; font-size:13px; color:var(--text-3); }
.field { color:var(--text); }
.acts { display:flex; gap:8px; justify-content:flex-end; margin-top:12px; }
.acts .sp { flex:1; }
.av { width:40px; height:40px; background:var(--accent-soft); color:var(--accent); font-weight:600; }
.off .k, .off .av { opacity:.55; }
.tag.warn { color:var(--warn); border-color:var(--warn); }
.editor { padding:14px; border-top:1px solid var(--line); background:var(--raise); }
.editor .field { background-color:var(--surface); }
.err { margin-top:10px; }
</style>
