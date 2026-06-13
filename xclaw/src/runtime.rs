use std::sync::Arc;

use anyhow::{Result, anyhow};
use tokio::{
    sync::{Mutex, RwLock, broadcast, oneshot},
    task::JoinHandle,
    time::{Duration, timeout},
};

use crate::{
    channel::{ChannelInfo, ChannelLoginEvent, ChannelSupervisor},
    codex::CodexAppServerClient,
    config::load_config,
    event::{ChannelEvent, MessageEvent, RuntimeEvent, RuntimeState},
    logger::init_tracing,
    message_history::{MessageCursor, MessageHistory},
    router::MessageRouter,
    thread_store::ThreadStore,
};

#[derive(Clone, Debug, Default)]
pub struct ChannelStatusSnapshot {
    pub connected: bool,
    pub account_id: Option<String>,
    pub last_error: Option<String>,
    pub payload: Option<ChannelInfo>,
}

pub struct XClawRuntime {
    inner: Arc<RuntimeInner>,
}

struct RuntimeInner {
    runtime_events_tx: broadcast::Sender<RuntimeEvent>,
    channel_events_tx: broadcast::Sender<ChannelEvent>,
    message_events_tx: broadcast::Sender<MessageEvent>,
    state: Mutex<RuntimeState>,
    channel_status: Mutex<ChannelStatusSnapshot>,
    message_history: Mutex<Option<MessageHistory>>,
    shutdown_tx: Mutex<Option<oneshot::Sender<()>>>,
    join_handle: Mutex<Option<JoinHandle<Result<()>>>>,
}

impl XClawRuntime {
    pub fn new() -> Self {
        let (runtime_events_tx, _) = broadcast::channel(128);
        let (channel_events_tx, _) = broadcast::channel(128);
        let (message_events_tx, _) = broadcast::channel(512);
        Self {
            inner: Arc::new(RuntimeInner {
                runtime_events_tx,
                channel_events_tx,
                message_events_tx,
                state: Mutex::new(RuntimeState::Created),
                channel_status: Mutex::new(ChannelStatusSnapshot::default()),
                message_history: Mutex::new(None),
                shutdown_tx: Mutex::new(None),
                join_handle: Mutex::new(None),
            }),
        }
    }

    pub fn subscribe_runtime(&self) -> broadcast::Receiver<RuntimeEvent> {
        self.inner.runtime_events_tx.subscribe()
    }

    pub fn subscribe_channel(&self) -> broadcast::Receiver<ChannelEvent> {
        self.inner.channel_events_tx.subscribe()
    }

    pub fn subscribe_message(&self) -> broadcast::Receiver<MessageEvent> {
        self.inner.message_events_tx.subscribe()
    }

    pub async fn state(&self) -> RuntimeState {
        *self.inner.state.lock().await
    }

    pub async fn channel_status(&self) -> ChannelStatusSnapshot {
        self.inner.channel_status.lock().await.clone()
    }

    pub async fn query_messages(
        &self,
        cursor: MessageCursor,
        limit: usize,
    ) -> Result<crate::MessagePage> {
        let history = self.inner.message_history.lock().await.clone();
        match history {
            Some(history) => history.query(cursor, limit).await,
            None => Ok(crate::MessagePage {
                records: Vec::new(),
                has_more: false,
            }),
        }
    }

    pub async fn start(&self) -> Result<()> {
        {
            let mut state = self.inner.state.lock().await;
            match *state {
                RuntimeState::Created | RuntimeState::Stopped | RuntimeState::Failed => {
                    *state = RuntimeState::Starting;
                    *self.inner.channel_status.lock().await = ChannelStatusSnapshot::default();
                }
                RuntimeState::Starting | RuntimeState::Ready | RuntimeState::Stopping => {
                    return Err(anyhow!("xclaw runtime is already active: {state:?}"));
                }
            }
        }
        self.emit_runtime(RuntimeEvent::StatusChanged {
            state: RuntimeState::Starting,
        });

        let (shutdown_tx, shutdown_rx) = oneshot::channel();
        let runtime_events_tx = self.inner.runtime_events_tx.clone();
        let channel_events_tx = self.inner.channel_events_tx.clone();
        let message_events_tx = self.inner.message_events_tx.clone();
        let inner = self.inner.clone();
        let join_handle = tokio::spawn(async move {
            let result = run_service(
                runtime_events_tx.clone(),
                channel_events_tx,
                message_events_tx,
                inner.clone(),
                shutdown_rx,
            )
            .await;
            let final_state = if result.is_ok() {
                RuntimeState::Stopped
            } else {
                RuntimeState::Failed
            };
            *inner.state.lock().await = final_state;
            let _ = runtime_events_tx.send(RuntimeEvent::StatusChanged { state: final_state });
            match &result {
                Ok(()) => {
                    let _ = runtime_events_tx.send(RuntimeEvent::Stopped);
                }
                Err(err) => {
                    let _ = runtime_events_tx.send(RuntimeEvent::Failed {
                        message: err.to_string(),
                    });
                }
            }
            result
        });

        *self.inner.shutdown_tx.lock().await = Some(shutdown_tx);
        *self.inner.join_handle.lock().await = Some(join_handle);
        Ok(())
    }

    pub async fn stop(&self) -> Result<()> {
        {
            let mut state = self.inner.state.lock().await;
            match *state {
                RuntimeState::Created | RuntimeState::Stopped | RuntimeState::Failed => {
                    return Ok(());
                }
                RuntimeState::Stopping => {}
                RuntimeState::Starting | RuntimeState::Ready => {
                    *state = RuntimeState::Stopping;
                    self.emit_runtime(RuntimeEvent::StatusChanged {
                        state: RuntimeState::Stopping,
                    });
                    self.emit_runtime(RuntimeEvent::Stopping);
                }
            }
        }

        if let Some(tx) = self.inner.shutdown_tx.lock().await.take() {
            let _ = tx.send(());
        }
        self.wait_stopped().await
    }

    pub async fn wait_stopped(&self) -> Result<()> {
        let join_handle = self.inner.join_handle.lock().await.take();
        if let Some(join_handle) = join_handle {
            join_handle.await??;
        }
        Ok(())
    }

    fn emit_runtime(&self, event: RuntimeEvent) {
        let _ = self.inner.runtime_events_tx.send(event);
    }
}

impl Default for XClawRuntime {
    fn default() -> Self {
        Self::new()
    }
}

async fn run_service(
    runtime_events_tx: broadcast::Sender<RuntimeEvent>,
    channel_events_tx: broadcast::Sender<ChannelEvent>,
    message_events_tx: broadcast::Sender<MessageEvent>,
    inner: Arc<RuntimeInner>,
    shutdown_rx: oneshot::Receiver<()>,
) -> Result<()> {
    let result = run_service_inner(
        runtime_events_tx,
        channel_events_tx,
        message_events_tx,
        inner.clone(),
        shutdown_rx,
    )
    .await;
    if let Err(err) = &result {
        let mut status = inner.channel_status.lock().await;
        status.connected = false;
        status.last_error = Some(err.to_string());
        tracing::error!(error = %err, "xclaw runtime failed");
    }
    result
}

async fn run_service_inner(
    runtime_events_tx: broadcast::Sender<RuntimeEvent>,
    channel_events_tx: broadcast::Sender<ChannelEvent>,
    message_events_tx: broadcast::Sender<MessageEvent>,
    inner: Arc<RuntimeInner>,
    mut shutdown_rx: oneshot::Receiver<()>,
) -> Result<()> {
    let (paths, config) = load_config()?;
    init_tracing(&paths.logs);
    tracing::info!(home = %paths.home, "xclaw starting");

    let message_history = MessageHistory::open(&paths.history, message_events_tx.clone()).await?;
    *inner.message_history.lock().await = Some(message_history.clone());

    let thread_store = Arc::new(RwLock::new(ThreadStore::new(format!(
        "{}/threads.json",
        paths.state
    ))));
    let known_store = thread_store.clone();
    let known_thread_count = Arc::new(move || {
        known_store
            .try_read()
            .map(|store| store.size())
            .unwrap_or_default()
    });

    let codex = CodexAppServerClient::new(config.clone(), paths.clone(), known_thread_count);
    let channel = ChannelSupervisor::new(config.clone(), paths.clone());
    let router = MessageRouter::new(
        config,
        channel.clone(),
        codex.clone(),
        thread_store,
        message_history,
    );

    let messages = channel.take_message_receiver().await?;
    let login_events = channel.take_login_receiver().await?;
    let approvals = codex.take_approval_receiver().await?;

    let login_events_tx = channel_events_tx.clone();
    let login_events_inner = inner.clone();
    tokio::spawn(async move {
        let mut login_events = login_events;
        while let Some(event) = login_events.recv().await {
            apply_login_event_to_status(&login_events_inner, &event).await;
            let _ = login_events_tx.send(event.into());
        }
    });

    tracing::info!("starting codex app-server client");
    tokio::select! {
        result = codex.start() => {
            if let Err(err) = result {
                return Err(err);
            }
        }
        _ = &mut shutdown_rx => {
            return Ok(());
        }
    }

    tracing::info!("starting channel worker");
    tokio::select! {
        result = channel.start() => {
            if let Err(err) = result {
                let _ = timeout(Duration::from_secs(5), codex.stop()).await;
                return Err(err);
            }
            let status = channel.status().await;
            let ready_event = status
                .account_id
                .clone()
                .zip(status.payload.clone())
                .map(|(account_id, channel)| ChannelEvent::Ready {
                    account_id,
                    channel,
                });
            let mut cached = inner.channel_status.lock().await;
            cached.connected = status.ready;
            cached.account_id = status.account_id;
            cached.payload = status.payload;
            cached.last_error = status.last_error;
            drop(cached);
            if let Some(event) = ready_event {
                tracing::info!("channel ready status emitted");
                let _ = channel_events_tx.send(event);
            } else {
                tracing::warn!("channel worker started without account payload; ready event not emitted");
            }
        }
        _ = &mut shutdown_rx => {
            let _ = timeout(Duration::from_secs(5), codex.stop()).await;
            return Ok(());
        }
    }
    tracing::info!("xclaw ready");
    *inner.state.lock().await = RuntimeState::Ready;
    let _ = runtime_events_tx.send(RuntimeEvent::StatusChanged {
        state: RuntimeState::Ready,
    });
    let _ = runtime_events_tx.send(RuntimeEvent::Ready);

    let router_for_messages = router.clone();
    tokio::spawn(async move {
        router_for_messages.run_messages(messages).await;
    });
    let router_for_approvals = router.clone();
    tokio::spawn(async move {
        router_for_approvals.run_approvals(approvals).await;
    });

    let _ = shutdown_rx.await;
    tracing::info!("received shutdown signal, stopping...");
    let _ = timeout(Duration::from_secs(5), channel.stop()).await;
    inner.channel_status.lock().await.connected = false;
    let _ = timeout(Duration::from_secs(5), codex.stop()).await;
    Ok(())
}

async fn apply_login_event_to_status(inner: &RuntimeInner, event: &ChannelLoginEvent) {
    match event {
        ChannelLoginEvent::Succeeded {
            account_id,
            base_url,
            cdn_base_url,
            enabled,
            configured,
            name,
            ..
        } => {
            let payload = ChannelInfo {
                account_id: account_id.clone(),
                base_url: base_url.clone(),
                cdn_base_url: cdn_base_url.clone(),
                enabled: *enabled,
                configured: *configured,
                name: name.clone(),
            };
            let mut status = inner.channel_status.lock().await;
            status.connected = true;
            status.account_id = Some(account_id.clone());
            status.last_error = None;
            status.payload = Some(payload);
        }
        ChannelLoginEvent::Failed { error, .. } => {
            let mut status = inner.channel_status.lock().await;
            status.connected = false;
            status.last_error = Some(error.clone());
        }
        ChannelLoginEvent::Started { .. }
        | ChannelLoginEvent::Qr { .. }
        | ChannelLoginEvent::Status { .. } => {}
    }
}
