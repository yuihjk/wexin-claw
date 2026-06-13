export type NativeEvent = {
  type: string
  payload?: unknown
}

type WebKitMessageHandler = {
  postMessage: (message: unknown) => void
}

declare global {
  interface Window {
    webkit?: {
      messageHandlers?: {
        xclaw?: WebKitMessageHandler
      }
    }
    __xclawNativeEvent?: (event: NativeEvent) => void
  }
}

function post(message: unknown) {
  const handler = window.webkit?.messageHandlers?.xclaw
  if (!handler) {
    window.__xclawNativeEvent?.({
      type: 'error',
      payload: { message: 'Native bridge is unavailable. Run inside the Swift app.' },
    })
    return
  }
  handler.postMessage(message)
}

export function startXClaw() {
  post({ type: 'start' })
}

export function stopXClaw() {
  post({ type: 'stop' })
}

export function sendControl(method: string, params: Record<string, unknown> = {}) {
  const id = `${Date.now()}-${Math.random().toString(16).slice(2)}`
  post({
    type: 'send',
    payload: {
      id,
      method,
      params,
    },
  })
  return id
}

export function queryChannelStatus() {
  sendControl('channel.status')
}

export function logoutChannel(accountId?: string) {
  sendControl('channel.logout', accountId ? { accountId } : {})
}

export function queryHistory(params: { mode?: 'latest' | 'before' | 'after'; cursorId?: number; limit?: number } = {}) {
  return sendControl('history.query', {
    mode: params.mode ?? 'latest',
    cursorId: params.cursorId ?? 0,
    limit: params.limit ?? 100,
  })
}
