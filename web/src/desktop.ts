/** 运行在 mobot 桌面端（Tauri）里时，通过两个受限的命令更新托盘角标、发系统通知。 */

type Invoke = (cmd: string, args?: Record<string, unknown>) => Promise<unknown>

function invoker(): Invoke | null {
  const w = window as unknown as { __TAURI_INTERNALS__?: { invoke?: Invoke } }
  return w.__TAURI_INTERNALS__?.invoke ?? null
}

export const isDesktop = () => invoker() !== null

/** 托盘与程序坞角标：等你确认的项数 + 未读条数。 */
export function reportStatus(pending: number, unread = 0) {
  invoker()?.('desktop_status', { status: { pending, unread } }).catch(() => {})
}

/** 系统通知（只放标题和一句摘要）。 */
export function desktopNotify(title: string, body: string) {
  invoker()?.('desktop_notify', { title, body }).catch(() => {})
}
