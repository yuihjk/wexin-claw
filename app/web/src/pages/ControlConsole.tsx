import { Show, createEffect, createSignal, onCleanup, type JSX } from 'solid-js'
import type { NativeEvent } from '../nativeBridge'
import { logoutChannel, queryChannelStatus, startXClaw } from '../nativeBridge'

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

function ControlConsole() {
  const [activeSection, setActiveSection] = createSignal<ActiveSection>('channel')
  const [channel, setChannel] = createSignal<ChannelState>({ connected: false })

  function append(event: NativeEvent) {
    const payload = payloadObject(event.payload)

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
    if (activeSection() !== 'channel') {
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

  onCleanup(() => {
    window.__xclawNativeEvent = undefined
  })

  return (
    <main class="dashboard">
      <aside class="sidebar">
        <div class="sidebar-brand">xClaw</div>
        <nav class="sidebar-nav" aria-label="Dashboard navigation">
          <NavItem active={activeSection() === 'channel'} onClick={() => setActiveSection('channel')}>
            Channel
          </NavItem>
          <NavItem active={activeSection() === 'agent'} onClick={() => setActiveSection('agent')}>
            Agent
          </NavItem>
          <NavItem active={activeSection() === 'history'} onClick={() => setActiveSection('history')}>
            History
          </NavItem>
          <NavItem active={activeSection() === 'cron'} onClick={() => setActiveSection('cron')}>
            Cron
          </NavItem>
        </nav>
      </aside>

      <section class="dashboard-content">
        <header class="toolbar">
          <div>
            <h1>{sectionTitle(activeSection())}</h1>
          </div>
        </header>

        {activeSection() === 'channel' && <ChannelPanel channel={channel()} />}
        {activeSection() === 'agent' && <section class="blank-panel" aria-label="Agent" />}
        {activeSection() === 'history' && <section class="blank-panel" aria-label="History" />}
        {activeSection() === 'cron' && <section class="blank-panel" aria-label="Cron" />}
      </section>
    </main>
  )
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

function NavItem(props: { active: boolean; onClick: () => void; children: JSX.Element }) {
  return (
    <div
      classList={{ 'nav-item': true, active: props.active }}
      role="button"
      tabIndex={0}
      onClick={props.onClick}
      onKeyDown={(event) => {
        if (event.key === 'Enter' || event.key === ' ') {
          event.preventDefault()
          props.onClick()
        }
      }}
    >
      {props.children}
    </div>
  )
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
