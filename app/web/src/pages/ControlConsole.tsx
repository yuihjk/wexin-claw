import { A, useLocation } from '@solidjs/router'
import { For, Show, createContext, createEffect, createSignal, onCleanup, useContext, type Accessor, type JSX } from 'solid-js'
import type { NativeEvent } from '../nativeBridge'
import { logoutChannel, queryChannelStatus, queryHistory, startXClaw } from '../nativeBridge'

type ActiveSection = 'channel' | 'agent' | 'history' | 'cron'

type ChannelInfo = {
  accountId?: string
  baseUrl?: string
  cdnBaseUrl?: string
  enabled?: boolean
  configured?: boolean
  name?: string
}

type ChannelState = {
  connected: boolean
  accountId?: string
  qrcodeUrl?: string
  loginStatus?: string
  message?: string
  error?: string
  checking?: boolean
  info?: ChannelInfo
}

type HistoryRecord = {
  id: number
  kind: string
  messageId?: string
  senderId: number
  recipientId: number
  text: string
  hasMedia: boolean
  channelTimestamp?: number
}

type ConsoleContextValue = {
  channel: Accessor<ChannelState>
  historyRecords: Accessor<HistoryRecord[]>
  historyLoading: Accessor<boolean>
  historyLoadingMore: Accessor<boolean>
  historyHasMore: Accessor<boolean>
  historyError: Accessor<string | undefined>
  loadOlderHistory: () => void
}

const ConsoleContext = createContext<ConsoleContextValue>()

function payloadObject(payload: unknown): Record<string, unknown> {
  return payload && typeof payload === 'object' ? payload as Record<string, unknown> : {}
}

function payloadString(payload: Record<string, unknown>, key: string) {
  const value = payload[key]
  return typeof value === 'string' && value.trim() ? value : undefined
}

function payloadBoolean(payload: Record<string, unknown>, key: string) {
  const value = payload[key]
  return typeof value === 'boolean' ? value : undefined
}

function payloadNumber(payload: Record<string, unknown>, key: string) {
  const value = payload[key]
  return typeof value === 'number' && Number.isFinite(value) ? value : undefined
}

function channelInfoFromPayload(payload: Record<string, unknown>): ChannelInfo {
  return {
    accountId: payloadString(payload, 'accountId'),
    baseUrl: payloadString(payload, 'baseUrl'),
    cdnBaseUrl: payloadString(payload, 'cdnBaseUrl'),
    enabled: payloadBoolean(payload, 'enabled'),
    configured: payloadBoolean(payload, 'configured'),
    name: payloadString(payload, 'name'),
  }
}

function isPreparingRuntime(status?: string) {
  return status === 'starting' || status === 'ready'
}

function ControlConsole(props: { children?: JSX.Element }) {
  const location = useLocation()
  const [channel, setChannel] = createSignal<ChannelState>({ connected: false })
  const [historyRecords, setHistoryRecords] = createSignal<HistoryRecord[]>([])
  const [historyLoaded, setHistoryLoaded] = createSignal(false)
  const [historyLoading, setHistoryLoading] = createSignal(false)
  const [historyLoadingMore, setHistoryLoadingMore] = createSignal(false)
  const [historyHasMore, setHistoryHasMore] = createSignal(false)
  const [historyError, setHistoryError] = createSignal<string>()
  const [latestHistoryRequestId, setLatestHistoryRequestId] = createSignal<string>()
  const [olderHistoryRequestId, setOlderHistoryRequestId] = createSignal<string>()

  function append(event: NativeEvent) {
    const payload = payloadObject(event.payload)

    if (event.type === 'history-result') {
      const requestId = payloadString(payload, 'requestId')
      const error = payloadString(payload, 'error')
      if (requestId && (requestId === latestHistoryRequestId() || (historyLoading() && !latestHistoryRequestId()))) {
        setHistoryLoading(false)
        setLatestHistoryRequestId(undefined)
        if (error) {
          setHistoryError(error)
          return
        }
        setHistoryLoaded(true)
        setHistoryError(undefined)
        setHistoryHasMore(payloadBoolean(payload, 'hasMore') ?? false)
        setHistoryRecords(recordsFromPayload(payload))
        return
      }
      if (requestId && (requestId === olderHistoryRequestId() || (historyLoadingMore() && !olderHistoryRequestId()))) {
        setHistoryLoadingMore(false)
        setOlderHistoryRequestId(undefined)
        if (error) {
          setHistoryError(error)
          return
        }
        setHistoryError(undefined)
        setHistoryHasMore(payloadBoolean(payload, 'hasMore') ?? false)
        setHistoryRecords((records) => mergeHistoryRecords(recordsFromPayload(payload), records))
        return
      }
    }

    if (event.type === 'message-recorded') {
      const record = historyRecordFromPayload(payload)
      if (record && isVisibleHistoryRecord(record)) {
        setHistoryRecords((records) => mergeHistoryRecords(records, [record]))
      }
    }

    if (event.type === 'error' && (historyLoading() || historyLoadingMore())) {
      setHistoryLoading(false)
      setHistoryLoadingMore(false)
      setLatestHistoryRequestId(undefined)
      setOlderHistoryRequestId(undefined)
      setHistoryError(payloadString(payload, 'message') ?? '加载聊天记录失败')
    }

    if (event.type === 'process-status' || event.type === 'runtime-status') {
      const status = payloadString(payload, 'status')
      if (status) {
        if (isPreparingRuntime(status)) {
          setChannel((state) => {
            if (state.connected) {
              return state
            }
            return {
              ...state,
              checking: false,
              loginStatus: state.qrcodeUrl ? state.loginStatus : '准备登录',
              message: state.qrcodeUrl ? state.message : 'xclaw 正在准备 Channel 登录',
              error: undefined,
            }
          })
        }
        return
      }
    }

    if (event.type === 'runtime-ready') {
      return
    }

    if (event.type === 'channel-status') {
      const connected = payload.connected === true
      const info = channelInfoFromPayload(payload)
      const lastError = payloadString(payload, 'lastError')
      const runtimeStatus = payloadString(payload, 'runtimeStatus')
      setChannel((state) => ({
        ...state,
        connected,
        accountId: info.accountId || payloadString(payload, 'accountId'),
        info,
        error: lastError,
        checking: false,
        loginStatus: connected
          ? undefined
          : !state.qrcodeUrl && !lastError && isPreparingRuntime(runtimeStatus)
            ? '准备登录'
            : state.loginStatus,
        message: connected
          ? state.message
          : !state.qrcodeUrl && !lastError && isPreparingRuntime(runtimeStatus)
            ? 'xclaw 正在准备 Channel 登录'
            : state.message === '正在查询 Channel 状态'
              ? undefined
              : state.message,
        qrcodeUrl: connected ? undefined : state.qrcodeUrl,
      }))
    }

    if (event.type === 'channel-login-started') {
      setChannel((state) => ({
        ...state,
        connected: false,
        checking: false,
        loginStatus: '准备登录',
        message: payloadString(payload, 'message') ?? '等待扫码登录',
        error: undefined,
      }))
    }

    if (event.type === 'channel-login-qr') {
      setChannel((state) => ({
        ...state,
        connected: false,
        qrcodeUrl: payloadString(payload, 'qrcodeUrl'),
        loginStatus: '等待扫码',
        message: payloadString(payload, 'message') ?? '请使用微信扫码登录',
        error: undefined,
      }))
    }

    if (event.type === 'channel-login-status') {
      setChannel((state) => ({
        ...state,
        loginStatus: payloadString(payload, 'status'),
        message: payloadString(payload, 'message') ?? state.message,
      }))
    }

    if (event.type === 'channel-login-succeeded') {
      const info = channelInfoFromPayload(payload)
      setChannel({
        connected: true,
        accountId: info.accountId,
        info,
        qrcodeUrl: undefined,
        checking: false,
        loginStatus: undefined,
        message: 'Channel 已登录',
      })
    }

    if (event.type === 'channel-login-failed') {
      setChannel((state) => ({
        ...state,
        connected: false,
        checking: false,
        error: payloadString(payload, 'error') ?? '登录失败',
      }))
    }

    if (event.type === 'channel-logged-out') {
      setChannel({
        connected: false,
        checking: false,
        message: '已退出 Channel',
      })
      startXClaw()
    }
  }

  createEffect(() => {
    window.__xclawNativeEvent = append
    startXClaw()
  })

  createEffect(() => {
    if (activeSectionFromPath(location.pathname) !== 'channel') {
      return
    }
    setChannel((state) => ({
      ...state,
      checking: true,
      message: state.connected || state.loginStatus === '准备登录'
        ? state.message
        : state.message ?? '正在查询 Channel 状态',
    }))
    queryChannelStatus()
  })

  createEffect(() => {
    if (activeSectionFromPath(location.pathname) !== 'history' || historyLoaded() || historyLoading()) {
      return
    }
    setHistoryLoading(true)
    setHistoryError(undefined)
    setLatestHistoryRequestId(queryHistory({ mode: 'latest', limit: 100 }))
  })

  function loadOlderHistory() {
    const first = historyRecords()[0]
    if (!first || historyLoading() || historyLoadingMore() || !historyHasMore()) {
      return
    }
    setHistoryLoadingMore(true)
    setHistoryError(undefined)
    setOlderHistoryRequestId(queryHistory({ mode: 'before', cursorId: first.id, limit: 100 }))
  }

  onCleanup(() => {
    window.__xclawNativeEvent = undefined
  })

  return (
    <ConsoleContext.Provider
      value={{
        channel,
        historyRecords,
        historyLoading,
        historyLoadingMore,
        historyHasMore,
        historyError,
        loadOlderHistory,
      }}
    >
      <main class="dashboard">
        <aside class="sidebar">
          <div class="sidebar-brand">xClaw</div>
          <nav class="sidebar-nav" aria-label="Dashboard navigation">
            <NavItem href="/channel">Channel</NavItem>
            <NavItem href="/agent">Agent</NavItem>
            <NavItem href="/history">History</NavItem>
            <NavItem href="/cron">Cron</NavItem>
          </nav>
        </aside>

        <section class="dashboard-content">
          <header class="toolbar">
            <div>
              <h1>{sectionTitle(activeSectionFromPath(location.pathname))}</h1>
            </div>
          </header>

          {props.children}
        </section>
      </main>
    </ConsoleContext.Provider>
  )
}

function recordsFromPayload(payload: Record<string, unknown>) {
  const records = Array.isArray(payload.records) ? payload.records : []
  return records
    .map((value) => historyRecordFromPayload(payloadObject(value)))
    .filter((record): record is HistoryRecord => Boolean(record && isVisibleHistoryRecord(record)))
}

function historyRecordFromPayload(payload: Record<string, unknown>): HistoryRecord | undefined {
  const id = payloadNumber(payload, 'id')
  const kind = payloadString(payload, 'kind')
  const senderId = payloadNumber(payload, 'senderId')
  const recipientId = payloadNumber(payload, 'recipientId')
  if (id === undefined || !kind || senderId === undefined || recipientId === undefined) {
    return undefined
  }
  return {
    id,
    kind,
    messageId: payloadString(payload, 'messageId'),
    senderId,
    recipientId,
    text: payloadString(payload, 'text') ?? '',
    hasMedia: payloadBoolean(payload, 'hasMedia') ?? false,
    channelTimestamp: payloadNumber(payload, 'channelTimestamp'),
  }
}

function isVisibleHistoryRecord(record: HistoryRecord) {
  return record.kind === 'channel_inbound' || record.kind === 'channel_outbound'
}

function mergeHistoryRecords(...groups: HistoryRecord[][]) {
  const byId = new Map<number, HistoryRecord>()
  for (const group of groups) {
    for (const record of group) {
      byId.set(record.id, record)
    }
  }
  return Array.from(byId.values()).sort((a, b) => a.id - b.id)
}

function sectionTitle(section: ActiveSection) {
  if (section === 'agent') {
    return 'Agent'
  }
  if (section === 'history') {
    return 'History'
  }
  if (section === 'cron') {
    return 'Cron'
  }
  return 'Channel'
}

function activeSectionFromPath(pathname: string): ActiveSection {
  const section = pathname.split('/').filter(Boolean)[0]
  if (section === 'agent' || section === 'history' || section === 'cron') {
    return section
  }
  return 'channel'
}

function NavItem(props: { href: string; children: JSX.Element }) {
  return (
    <A href={props.href} class="nav-item" activeClass="active" inactiveClass="">
      {props.children}
    </A>
  )
}

function useConsole() {
  const context = useContext(ConsoleContext)
  if (!context) {
    throw new Error('ControlConsole route context is unavailable')
  }
  return context
}

export function ChannelConsolePage() {
  const { channel } = useConsole()
  return <ChannelPanel channel={channel()} />
}

export function AgentConsolePage() {
  return <BlankPanel label="Agent" />
}

export function HistoryConsolePage() {
  const history = useConsole()
  return (
    <HistoryPanel
      records={history.historyRecords()}
      loading={history.historyLoading()}
      loadingMore={history.historyLoadingMore()}
      hasMore={history.historyHasMore()}
      error={history.historyError()}
      onLoadMore={history.loadOlderHistory}
    />
  )
}

export function CronConsolePage() {
  return <BlankPanel label="Cron" />
}

function BlankPanel(props: { label: string }) {
  return <section class="blank-panel" aria-label={props.label} />
}

function ChannelPanel(props: { channel: ChannelState }) {
  const info = () => props.channel.info
  const accountId = () => info()?.accountId || props.channel.accountId
  const shouldShowQrArea = () => props.channel.qrcodeUrl || props.channel.loginStatus === '等待扫码'

  return (
    <section class="panel channel-panel">
      <Show
        when={props.channel.connected}
        fallback={
          <>
            <div class="panel-header">
              <h2>Channel 登录</h2>
            </div>
            <div class="login-panel">
              {shouldShowQrArea() && (
                props.channel.qrcodeUrl ? (
                  <>
                    <div class="login-qr">
                      <img src={props.channel.qrcodeUrl} alt="Channel login QR code" />
                    </div>
                    <a class="login-link" href={props.channel.qrcodeUrl} target="_blank" rel="noreferrer">
                      打开二维码链接
                    </a>
                  </>
                ) : (
                  <div class="qr-placeholder">等待二维码</div>
                )
              )}
              <div class="login-state">
                <strong>{props.channel.checking ? '正在查询' : props.channel.loginStatus || '未登录'}</strong>
                <span>{props.channel.error || props.channel.message || '启动 Channel 后将显示登录二维码'}</span>
              </div>
            </div>
          </>
        }
      >
        <div class="panel-header">
          <h2>Channel 信息</h2>
          <button type="button" class="danger" onClick={() => logoutChannel(accountId())}>退出</button>
        </div>
        <div class="detail-list">
          <Detail label="Account ID" value={accountId()} />
          <Detail label="Name" value={info()?.name} />
          <Detail label="Base URL" value={info()?.baseUrl} />
          <Detail label="CDN Base URL" value={info()?.cdnBaseUrl} />
          <Detail label="Enabled" value={formatBoolean(info()?.enabled)} />
          <Detail label="Configured" value={formatBoolean(info()?.configured)} />
        </div>
      </Show>
    </section>
  )
}

function HistoryPanel(props: {
  records: HistoryRecord[]
  loading: boolean
  loadingMore: boolean
  hasMore: boolean
  error?: string
  onLoadMore: () => void
}) {
  let listElement: HTMLDivElement | undefined
  let initialScrolled = false
  let previousScrollHeight = 0

  createEffect(() => {
    const count = props.records.length
    if (!listElement || props.loading || count === 0) {
      return
    }
    if (!initialScrolled) {
      listElement.scrollTop = listElement.scrollHeight
      initialScrolled = true
      return
    }
    if (previousScrollHeight > 0) {
      const delta = listElement.scrollHeight - previousScrollHeight
      if (delta > 0) {
        listElement.scrollTop += delta
        previousScrollHeight = 0
      }
    }
  })

  return (
    <section class="panel history-panel">
      <div class="panel-header">
        <h2>聊天记录</h2>
      </div>
      <div
        ref={listElement}
        class="history-list"
        onScroll={(event) => {
          if (props.hasMore && !props.loading && !props.loadingMore && event.currentTarget.scrollTop <= 80) {
            previousScrollHeight = event.currentTarget.scrollHeight
            props.onLoadMore()
          }
        }}
      >
        <Show when={!props.error} fallback={<div class="empty">{props.error}</div>}>
          <Show
            when={!props.loading}
            fallback={<div class="empty">正在加载聊天记录</div>}
          >
            <Show
              when={props.records.length > 0}
              fallback={<div class="empty">暂无聊天记录</div>}
            >
              <div class="history-boundary">
                {props.loadingMore ? '正在加载更早记录' : props.hasMore ? '向上滚动加载更早记录' : '已加载全部'}
              </div>
              <For each={props.records}>
                {(record) => <HistoryRow record={record} />}
              </For>
            </Show>
          </Show>
        </Show>
      </div>
    </section>
  )
}

function HistoryRow(props: { record: HistoryRecord }) {
  const outgoing = () => props.record.kind === 'channel_outbound'

  return (
    <article class="history-row">
      <div class="history-meta">
        <strong>{outgoing() ? '机器人' : '微信'}</strong>
        <span>{formatRecordTime(props.record)}</span>
      </div>
      <div class="history-bubble">
        <Show when={props.record.text || props.record.hasMedia} fallback={<span class="muted-text">空消息</span>}>
          {props.record.hasMedia && <span class="media-chip">media</span>}
          <span>{props.record.text}</span>
        </Show>
      </div>
    </article>
  )
}

function formatRecordTime(record: HistoryRecord) {
  const timestamp = record.channelTimestamp
  const seconds = timestamp
    ? timestamp > 10_000_000_000
      ? Math.floor(timestamp / 1000)
      : timestamp
    : Math.floor(record.id / 1024)
  if (!seconds) {
    return '-'
  }
  return new Date(seconds * 1000).toLocaleString()
}

function Detail(props: { label: string; value?: string }) {
  return (
    <div class="detail-row">
      <span>{props.label}</span>
      <strong>{props.value || '-'}</strong>
    </div>
  )
}

function formatBoolean(value?: boolean) {
  if (value === undefined) {
    return undefined
  }
  return value ? 'Yes' : 'No'
}

export default ControlConsole
