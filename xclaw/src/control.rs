use std::sync::Arc;

use anyhow::{Context, Result, anyhow};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::{
        UnixStream,
        unix::{OwnedReadHalf, OwnedWriteHalf},
    },
    sync::{Mutex, mpsc},
};

use crate::{
    channel::ChannelSupervisor,
    codex::CodexAppServerClient,
    logger::Logger,
    types::{AppServerStatus, AppServerStatusSnapshot},
};

const CONTROL_SOCKET_ENV: &str = "XCLAW_CONTROL_SOCKET";
const PROTOCOL_VERSION: u64 = 1;

#[derive(Clone)]
pub struct ControlClient {
    inner: Arc<ControlInner>,
}

struct ControlInner {
    writer: Mutex<OwnedWriteHalf>,
    channel: ChannelSupervisor,
    codex: CodexAppServerClient,
    logger: Logger,
    shutdown_tx: mpsc::Sender<()>,
}

impl ControlClient {
    pub async fn from_env(
        channel: ChannelSupervisor,
        codex: CodexAppServerClient,
        logger: Logger,
        shutdown_tx: mpsc::Sender<()>,
    ) -> Result<Option<Self>> {
        let Some(socket_path) = std::env::var(CONTROL_SOCKET_ENV)
            .ok()
            .filter(|path| !path.trim().is_empty())
        else {
            return Ok(None);
        };

        logger
            .info(format!("control socket connecting path={socket_path}"))
            .await;
        let stream = UnixStream::connect(&socket_path)
            .await
            .with_context(|| format!("failed to connect control socket: {socket_path}"))?;
        let (reader, writer) = stream.into_split();
        let client = Self {
            inner: Arc::new(ControlInner {
                writer: Mutex::new(writer),
                channel,
                codex,
                logger,
                shutdown_tx,
            }),
        };
        client
            .send_event(
                "hello",
                json!({
                    "name": "xclaw",
                    "version": env!("CARGO_PKG_VERSION"),
                    "protocolVersion": PROTOCOL_VERSION,
                }),
            )
            .await?;
        client.spawn_reader(reader);
        Ok(Some(client))
    }

    pub async fn send_event(&self, event_type: &str, payload: Value) -> Result<()> {
        self.write_json(json!({ "type": event_type, "payload": payload }))
            .await
    }

    pub async fn send_status_changed(&self, component: &str, status: &str) -> Result<()> {
        self.send_event(
            "statusChanged",
            json!({
                "component": component,
                "status": status,
            }),
        )
        .await
    }

    fn spawn_reader(&self, reader: OwnedReadHalf) {
        let this = self.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(reader).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if line.trim().is_empty() {
                    continue;
                }
                let message = match serde_json::from_str::<Value>(&line) {
                    Ok(value) => value,
                    Err(err) => {
                        this.inner
                            .logger
                            .warn(format!("control ignored invalid JSON line: {err}: {line}"))
                            .await;
                        continue;
                    }
                };
                if let Err(err) = this.handle_message(message).await {
                    this.inner
                        .logger
                        .error(format!("control message handler failed: {err}"))
                        .await;
                }
            }
            this.inner.logger.warn("control socket closed").await;
        });
    }

    async fn handle_message(&self, message: Value) -> Result<()> {
        let id = message
            .get("id")
            .cloned()
            .ok_or_else(|| anyhow!("control request missing id"))?;
        let method = message
            .get("method")
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow!("control request missing method"))?;

        match method {
            "ping" => self.respond(id, json!({ "pong": true })).await,
            "status" => self.respond(id, self.status_payload().await).await,
            "shutdown" => {
                self.send_event("stopping", json!({ "reason": "shutdown requested" }))
                    .await?;
                self.respond(id, json!({ "accepted": true })).await?;
                if let Err(err) = self.inner.shutdown_tx.send(()).await {
                    self.inner
                        .logger
                        .warn(format!("control shutdown signal receiver dropped: {err}"))
                        .await;
                }
                Ok(())
            }
            _ => {
                self.respond_error(id, &format!("unknown control method: {method}"))
                    .await
            }
        }
    }

    async fn status_payload(&self) -> Value {
        let channel = self.inner.channel.status().await;
        let codex = self.inner.codex.status().await;
        json!({
            "channel": {
                "ready": channel.ready,
                "accountId": channel.account_id,
                "lastError": channel.last_error,
            },
            "codex": codex_status_json(codex),
        })
    }

    async fn respond(&self, id: Value, result: Value) -> Result<()> {
        self.write_json(json!({ "id": id, "ok": true, "result": result }))
            .await
    }

    async fn respond_error(&self, id: Value, error: &str) -> Result<()> {
        self.write_json(json!({ "id": id, "ok": false, "error": error }))
            .await
    }

    async fn write_json(&self, message: Value) -> Result<()> {
        let line = format!("{message}\n");
        let mut writer = self.inner.writer.lock().await;
        writer
            .write_all(line.as_bytes())
            .await
            .context("failed to write control message")
    }
}

fn codex_status_json(status: AppServerStatusSnapshot) -> Value {
    json!({
        "pid": status.pid,
        "status": app_server_status_name(status.status),
        "activeTurns": status.active_turns,
        "knownThreads": status.known_threads,
        "lastError": status.last_error,
        "lastCompletedTurnAt": status.last_completed_turn_at,
    })
}

fn app_server_status_name(status: AppServerStatus) -> &'static str {
    match status {
        AppServerStatus::Starting => "starting",
        AppServerStatus::Ready => "ready",
        AppServerStatus::Busy => "busy",
        AppServerStatus::Stopped => "stopped",
    }
}
