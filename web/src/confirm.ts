import { ref } from 'vue'
import { tr } from './i18n'
import { toast } from './session'

/** 不可撤销的操作点两次才执行：第一次标红并提示，3 秒内再点一次返回 true。 */
export function useConfirm() {
  const armed = ref<string | number | null>(null)
  let timer: number | undefined
  function confirmed(key: string | number): boolean {
    clearTimeout(timer)
    if (armed.value === key) {
      armed.value = null
      return true
    }
    armed.value = key
    toast(tr('再点一次确认删除'))
    timer = window.setTimeout(() => (armed.value = null), 3000)
    return false
  }
  return { armed, confirmed }
}
