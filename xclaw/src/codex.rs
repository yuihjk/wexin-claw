use std::{
    collections::HashMap,
    process::Stdio,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use anyhow::{Context, Result, anyhow};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, Command},
    sync::{Mutex, mpsc, oneshot},
    time::{Duration, timeout},
};

use crate::{
    protocol::{
        extract_completed_agent_text, extract_delta_text, extract_error_message, extract_thread_id,
        extract_turn_id, get_array_at, get_string_at,
    },
    types::{AppPaths, AppServerMode, AppServerStatus, AppServerStatusSnapshot, ClawConfig},
};

#[derive(Clone, Debug)]
pub struct CodexApprovalRequest {
    pub id: Value,
    pub method: String,
    pub thread_id: Option<String>,
    pub turn_id: Option<String>,
    pub message: String,
}

#[derive(Clone, Copy, Debug)]
pub enum CodexApprovalDecision {
    Accept,
    Decline,
}

struct ActiveTurn {
    turn_id: Option<String>,
    chunks: Vec<String>,
    tx: Option<oneshot::Sender<Result<String, String>>>,
}

#[derive(Clone)]
pub struct CodexAppServerClient {
    inner: Arc<CodexInner>,
}

struct CodexInner {
    config: ClawConfig,
    paths: AppPaths,
    known_thread_count: Arc<dyn Fn() -> usize + Send + Sync>,
    child: Mutex<Option<Child>>,
    stdin: Mutex<Option<ChildStdin>>,
    pending: Mutex<HashMap<String, oneshot::Sender<Result<Value, String>>>>,
    pending_approvals: Mutex<HashMap<String, Value>>,
    active_turns: Mutex<HashMap<String, ActiveTurn>>,
    next_id: AtomicU64,
    status: Mutex<AppServerStatus>,
    last_error: Mutex<Option<String>>,
    last_completed_turn_at: Mutex<Option<String>>,
    approval_tx: mpsc::Sender<CodexApprovalRequest>,
    approval_rx: Mutex<Option<mpsc::Receiver<CodexApprovalRequest>>>,
}

impl CodexAppServerClient {
    pub fn new(
        config: ClawConfig,
        paths: AppPaths,
        known_thread_count: Arc<dyn Fn() -> usize + Send + Sync>,
    ) -> Self {
        let (approval_tx, approval_rx) = mpsc::channel(32);
        Self {
            inner: Arc::new(CodexInner {
                config,
                paths,
                known_thread_count,
                child: Mutex::new(None),
                stdin: Mutex::new(None),
                pending: Mutex::new(HashMap::new()),
                pending_approvals: Mutex::new(HashMap::new()),
                active_turns: Mutex::new(HashMap::new()),
                next_id: AtomicU64::new(1),
                status: Mutex::new(AppServerStatus::Stopped),
                last_error: Mutex::new(None),
                last_completed_turn_at: Mutex::new(None),
                approval_tx,
                approval_rx: Mutex::new(Some(approval_rx)),
            }),
        }
    }

    pub async fn take_approval_receiver(&self) -> Result<mpsc::Receiver<CodexApprovalRequest>> {
        self.inner
            .approval_rx
            .lock()
            .await
            .take()
            .ok_or_else(|| anyhow!("codex approval receiver already taken"))
    }

    pub async fn start(&self) -> Result<()> {
        if self.inner.child.lock().await.is_some() {
            return Ok(());
        }
        self.ensure_app_server_daemon().await?;
        *self.inner.status.lock().await = AppServerStatus::Starting;

        let args = self.app_server_args();
        tracing::info!(
            mode = ?self.inner.config.codex_app_server_mode,
            bin = %self.inner.config.codex_bin,
            args = %args.join(" "),
            cwd = %self.inner.paths.workspace,
            "codex app-server starting"
        );
        let child_result = Command::new(&self.inner.config.codex_bin)
            .args(&args)
            .current_dir(&self.inner.paths.workspace)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .with_context(|| {
                format!(
                    "failed to spawn Codex CLI app-server using {}",
                    self.inner.config.codex_bin
                )
            });
        let mut child = match child_result {
            Ok(child) => child,
            Err(err) => {
                *self.inner.status.lock().await = AppServerStatus::Stopped;
                *self.inner.last_error.lock().await = Some(err.to_string());
                return Err(err);
            }
        };
        let Some(process_id) = child.id() else {
            let error = "Codex CLI app-server started without a process id".to_string();
            *self.inner.status.lock().await = AppServerStatus::Stopped;
            *self.inner.last_error.lock().await = Some(error.clone());
            return Err(anyhow!(error));
        };

        let stdout = child.stdout.take().context("codex stdout unavailable")?;
        let stderr = child.stderr.take().context("codex stderr unavailable")?;
        *self.inner.stdin.lock().await = child.stdin.take();
        *self.inner.child.lock().await = Some(child);
        self.spawn_stdout_reader(stdout, process_id);
        self.spawn_stderr_reader(stderr);

        let initialize_result = async {
            self.request(
                "initialize",
                Some(json!({
                    "clientInfo": {
                        "name": "codex_claw",
                        "title": "Codex Claw",
                        "version": "0.1.0"
                    }
                })),
            )
            .await?;
            self.notify("initialized", None).await
        }
        .await;
        if let Err(err) = initialize_result {
            let message = format!("failed to initialize Codex CLI app-server: {err}");
            self.stop().await;
            *self.inner.last_error.lock().await = Some(message.clone());
            return Err(anyhow!(message));
        }

        *self.inner.last_error.lock().await = None;
        *self.inner.status.lock().await = AppServerStatus::Ready;
        tracing::info!("codex app-server ready");
        Ok(())
    }

    pub async fn stop(&self) {
        *self.inner.status.lock().await = AppServerStatus::Stopped;
        *self.inner.stdin.lock().await = None;
        self.fail_running_work("codex app-server stopped").await;

        let child = self.inner.child.lock().await.take();
        if let Some(mut child) = child {
            let _ = child.kill().await;
        }
    }

    pub async fn start_thread(&self) -> Result<String> {
        self.ensure_started().await?;
        let mut params = json!({
            "cwd": self.inner.paths.workspace,
            "serviceName": "codex-claw"
        });
        add_optional(&mut params, "model", self.inner.config.codex_model.clone());
        add_optional(
            &mut params,
            "sandbox",
            self.inner.config.codex_sandbox.clone(),
        );
        add_optional(
            &mut params,
            "approvalPolicy",
            self.inner.config.codex_approval_policy.clone(),
        );
        add_optional(
            &mut params,
            "approvalsReviewer",
            self.inner.config.codex_approvals_reviewer.clone(),
        );
        tracing::info!(cwd = %self.inner.paths.workspace, "codex thread/start");
        let result = self.request("thread/start", Some(params)).await?;
        let thread_id = get_string_at(&result, &["thread", "id"])
            .ok_or_else(|| anyhow!("thread/start did not return thread.id"))?;
        tracing::info!(thread_id, "codex thread/start ok");
        Ok(thread_id)
    }

    pub async fn resume_thread(&self, thread_id: &str) -> Result<String> {
        self.ensure_started().await?;
        let mut params = json!({
            "threadId": thread_id,
            "cwd": self.inner.paths.workspace
        });
        add_optional(
            &mut params,
            "approvalPolicy",
            self.inner.config.codex_approval_policy.clone(),
        );
        add_optional(
            &mut params,
            "approvalsReviewer",
            self.inner.config.codex_approvals_reviewer.clone(),
        );
        add_optional(
            &mut params,
            "sandbox",
            self.inner.config.codex_sandbox.clone(),
        );
        tracing::info!(thread_id, "codex thread/resume");
        let result = self.request("thread/resume", Some(params)).await?;
        let resumed =
            get_string_at(&result, &["thread", "id"]).unwrap_or_else(|| thread_id.to_string());
        tracing::info!(thread_id = %resumed, "codex thread/resume ok");
        Ok(resumed)
    }

    pub async fn run_turn(&self, thread_id: &str, text: &str) -> Result<String> {
        self.ensure_started().await?;
        tracing::info!(
            thread_id,
            chars = text.chars().count(),
            "codex turn/start requested"
        );
        let (tx, rx) = oneshot::channel();
        self.inner.active_turns.lock().await.insert(
            thread_id.to_string(),
            ActiveTurn {
                turn_id: None,
                chunks: vec![],
                tx: Some(tx),
            },
        );

        let mut params = json!({
            "threadId": thread_id,
            "cwd": self.inner.paths.workspace,
            "input": [{ "type": "text", "text": text, "text_elements": [] }]
        });
        add_optional(&mut params, "model", self.inner.config.codex_model.clone());
        add_optional(
            &mut params,
            "approvalPolicy",
            self.inner.config.codex_approval_policy.clone(),
        );
        add_optional(
            &mut params,
            "approvalsReviewer",
            self.inner.config.codex_approvals_reviewer.clone(),
        );

        match self.request("turn/start", Some(params)).await {
            Ok(result) => {
                if let Some(turn_id) = extract_turn_id(&result) {
                    if let Some(turn) = self.inner.active_turns.lock().await.get_mut(thread_id) {
                        turn.turn_id = Some(turn_id.clone());
                    }
                    tracing::info!(thread_id, turn_id, "codex turn/start ok");
                } else {
                    tracing::warn!(thread_id, "codex turn/start ok without turn id");
                }
            }
            Err(err) => {
                self.inner.active_turns.lock().await.remove(thread_id);
                return Err(err);
            }
        }

        match timeout(Duration::from_millis(self.inner.config.turn_timeout_ms), rx).await {
            Ok(Ok(Ok(text))) => Ok(text),
            Ok(Ok(Err(error))) => Err(anyhow!(error)),
            Ok(Err(_)) => Err(anyhow!("codex turn response channel closed")),
            Err(_) => {
                tracing::error!(
                    thread_id,
                    timeout_ms = self.inner.config.turn_timeout_ms,
                    "codex turn timed out"
                );
                let turn_id = self
                    .inner
                    .active_turns
                    .lock()
                    .await
                    .remove(thread_id)
                    .and_then(|turn| turn.turn_id);
                self.decline_pending_approvals_for_thread(thread_id, "turn timed out")
                    .await;
                if let Some(turn_id) = turn_id {
                    let _ = self
                        .request(
                            "turn/interrupt",
                            Some(json!({ "threadId": thread_id, "turnId": turn_id })),
                        )
                        .await;
                }
                Err(anyhow!(
                    "Codex turn timed out after {}ms",
                    self.inner.config.turn_timeout_ms
                ))
            }
        }
    }

    pub async fn steer_turn(&self, thread_id: &str, turn_id: &str, text: &str) -> Result<()> {
        self.ensure_started().await?;
        self.request(
            "turn/steer",
            Some(json!({
                "threadId": thread_id,
                "expectedTurnId": turn_id,
                "input": [{ "type": "text", "text": text, "text_elements": [] }]
            })),
        )
        .await?;
        Ok(())
    }

    pub async fn resolve_approval(&self, id: &Value, decision: CodexApprovalDecision) -> bool {
        let key = rpc_id_key(id);
        let request = self.inner.pending_approvals.lock().await.remove(&key);
        let Some(request) = request else {
            return false;
        };
        let response = approval_response_for(&request, decision);
        let _ = self.respond(id.clone(), response).await;
        true
    }

    pub async fn status(&self) -> AppServerStatusSnapshot {
        let active_turns = self.inner.active_turns.lock().await.len();
        let status = *self.inner.status.lock().await;
        AppServerStatusSnapshot {
            pid: self
                .inner
                .child
                .lock()
                .await
                .as_ref()
                .and_then(|child| child.id()),
            status: if active_turns > 0 && status == AppServerStatus::Ready {
                AppServerStatus::Busy
            } else {
                status
            },
            active_turns,
            known_threads: (self.inner.known_thread_count)(),
            last_error: self.inner.last_error.lock().await.clone(),
            last_completed_turn_at: self.inner.last_completed_turn_at.lock().await.clone(),
        }
    }

    async fn ensure_started(&self) -> Result<()> {
        if self.inner.child.lock().await.is_none() {
            self.start().await?;
        }
        Ok(())
    }

    async fn ensure_app_server_daemon(&self) -> Result<()> {
        if self.inner.config.codex_app_server_mode != AppServerMode::Proxy
            || !self.inner.config.codex_daemon_start
        {
            return Ok(());
        }
        let status = Command::new(&self.inner.config.codex_bin)
            .args(["app-server", "daemon", "start"])
            .current_dir(&self.inner.paths.workspace)
            .status()
            .await
            .with_context(|| {
                format!(
                    "failed to start Codex CLI app-server daemon using {}",
                    self.inner.config.codex_bin
                )
            })?;
        if !status.success() {
            return Err(anyhow!("codex app-server daemon start failed: {status}"));
        }
        Ok(())
    }

    fn app_server_args(&self) -> Vec<&'static str> {
        match self.inner.config.codex_app_server_mode {
            AppServerMode::Direct => vec!["app-server"],
            AppServerMode::Proxy => vec!["app-server", "proxy"],
        }
    }

    async fn request(&self, method: &str, params: Option<Value>) -> Result<Value> {
        let id = self.inner.next_id.fetch_add(1, Ordering::SeqCst);
        let id_value = json!(id);
        let key = id.to_string();
        let mut message = json!({ "id": id, "method": method });
        if let Some(params) = params {
            message["params"] = params;
        }
        let (tx, rx) = oneshot::channel();
        self.inner.pending.lock().await.insert(key.clone(), tx);
        if let Err(err) = self.write_json(message).await {
            self.inner.pending.lock().await.remove(&key);
            return Err(err);
        }
        match rx.await.context("codex response sender dropped")? {
            Ok(value) => Ok(value),
            Err(error) => {
                let _ = id_value;
                Err(anyhow!(error))
            }
        }
    }

    async fn notify(&self, method: &str, params: Option<Value>) -> Result<()> {
        let mut message = json!({ "method": method });
        if let Some(params) = params {
            message["params"] = params;
        }
        self.write_json(message).await
    }

    async fn respond(&self, id: Value, result: Value) -> Result<()> {
        self.write_json(json!({ "id": id, "result": result })).await
    }

    async fn respond_error(&self, id: Value, code: i64, message: &str) -> Result<()> {
        self.write_json(json!({ "id": id, "error": { "code": code, "message": message } }))
            .await
    }

    async fn write_json(&self, message: Value) -> Result<()> {
        let line = format!("{message}\n");
        let mut stdin_guard = self.inner.stdin.lock().await;
        let stdin = stdin_guard
            .as_mut()
            .ok_or_else(|| anyhow!("codex app-server stdin unavailable"))?;
        stdin
            .write_all(line.as_bytes())
            .await
            .context("failed to write codex rpc message")
    }

    fn spawn_stdout_reader(&self, stdout: tokio::process::ChildStdout, process_id: u32) {
        let this = self.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if !this.is_current_process(process_id).await {
                    return;
                }
                let Ok(message) = serde_json::from_str::<Value>(&line) else {
                    tracing::warn!(line, "ignoring non-JSON app-server line");
                    continue;
                };
                this.handle_message(message).await;
            }

            let current_child = {
                let mut child = this.inner.child.lock().await;
                if child.as_ref().and_then(Child::id) != Some(process_id) {
                    return;
                }
                child.take()
            };
            let unexpected = {
                let mut status = this.inner.status.lock().await;
                if *status == AppServerStatus::Stopped {
                    false
                } else {
                    *status = AppServerStatus::Stopped;
                    true
                }
            };
            *this.inner.stdin.lock().await = None;
            drop(current_child);

            if unexpected {
                let error = "codex app-server stdout closed".to_string();
                *this.inner.last_error.lock().await = Some(error.clone());
                this.fail_running_work(&error).await;
            }
        });
    }

    async fn is_current_process(&self, process_id: u32) -> bool {
        self.inner.child.lock().await.as_ref().and_then(Child::id) == Some(process_id)
    }

    async fn fail_running_work(&self, error: &str) {
        let pending = std::mem::take(&mut *self.inner.pending.lock().await);
        for (_, tx) in pending {
            let _ = tx.send(Err(error.to_string()));
        }
        self.inner.pending_approvals.lock().await.clear();

        let mut active = self.inner.active_turns.lock().await;
        for turn in active.values_mut() {
            if let Some(tx) = turn.tx.take() {
                let _ = tx.send(Err(error.to_string()));
            }
        }
        active.clear();
    }

    fn spawn_stderr_reader(&self, stderr: tokio::process::ChildStderr) {
        tokio::spawn(async move {
            let mut lines = BufReader::new(stderr).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                tracing::debug!(line, "codex stderr");
            }
        });
    }

    async fn handle_message(&self, message: Value) {
        if message.get("id").is_some() && message.get("method").is_some() {
            self.handle_server_request(message).await;
            return;
        }
        if let Some(id) = message.get("id") {
            let key = rpc_id_key(id);
            let tx = self.inner.pending.lock().await.remove(&key);
            if let Some(tx) = tx {
                let result = if let Some(error) = message.get("error") {
                    Err(get_string_at(error, &["message"])
                        .unwrap_or_else(|| "codex request failed".to_string()))
                } else {
                    Ok(message.get("result").cloned().unwrap_or(Value::Null))
                };
                let _ = tx.send(result);
            }
            return;
        }
        if let Some(method) = message.get("method").and_then(Value::as_str) {
            self.handle_notification(
                method,
                message.get("params").cloned().unwrap_or(Value::Null),
            )
            .await;
        }
    }

    async fn handle_notification(&self, method: &str, params: Value) {
        match method {
            "turn/started" => {
                if let Some(thread_id) = extract_thread_id(&params) {
                    if let Some(turn) = self.inner.active_turns.lock().await.get_mut(&thread_id) {
                        turn.turn_id = extract_turn_id(&params);
                    }
                    tracing::info!(
                        thread_id,
                        turn_id = extract_turn_id(&params),
                        "codex turn/started"
                    );
                }
            }
            "item/agentMessage/delta" => {
                if let Some(text) = extract_delta_text(&params) {
                    self.append_to_turn(&params, text, false).await;
                }
            }
            "item/completed" => {
                if let Some(text) = extract_completed_agent_text(&params) {
                    self.append_to_turn(&params, text, true).await;
                }
            }
            "turn/completed" => self.complete_turn(&params).await,
            "turn/failed" | "error" => {
                let message = extract_error_message(&params).unwrap_or_else(|| method.to_string());
                if is_transient_reconnect_message(&message) {
                    tracing::warn!(error = %message, "codex transient reconnect ignored");
                    return;
                }
                self.fail_latest_turn(message).await;
            }
            _ => {}
        }
    }

    async fn append_to_turn(&self, params: &Value, text: String, only_if_empty: bool) {
        let thread_id = extract_thread_id(params);
        let mut active = self.inner.active_turns.lock().await;
        let key = thread_id.or_else(|| active.keys().next().cloned());
        if let Some(key) = key {
            if let Some(turn) = active.get_mut(&key) {
                if only_if_empty && !turn.chunks.is_empty() {
                    return;
                }
                turn.chunks.push(text);
            }
        }
    }

    async fn complete_turn(&self, params: &Value) {
        let thread_id = extract_thread_id(params);
        let mut active = self.inner.active_turns.lock().await;
        let key = thread_id.or_else(|| active.keys().next().cloned());
        let Some(key) = key else {
            return;
        };
        let Some(mut turn) = active.remove(&key) else {
            return;
        };
        drop(active);
        self.clear_pending_approvals_for_thread(&key).await;
        *self.inner.last_completed_turn_at.lock().await =
            Some(chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true));
        let text = turn.chunks.join("").trim().to_string();
        tracing::info!(
            thread_id = %key,
            response_chars = text.chars().count(),
            "codex turn/completed"
        );
        if let Some(tx) = turn.tx.take() {
            let _ = tx.send(Ok(if text.is_empty() {
                "Codex 本轮没有返回文本。".to_string()
            } else {
                text
            }));
        }
    }

    async fn fail_latest_turn(&self, error: String) {
        let mut active = self.inner.active_turns.lock().await;
        let key = active.keys().next().cloned();
        if let Some(key) = key {
            if let Some(mut turn) = active.remove(&key) {
                tracing::error!(thread_id = %key, error, "codex turn failed");
                if let Some(tx) = turn.tx.take() {
                    let _ = tx.send(Err(error));
                }
            }
        }
    }

    async fn handle_server_request(&self, request: Value) {
        let id = request.get("id").cloned().unwrap_or(Value::Null);
        let method = request
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if is_approval_request(&method) {
            let key = rpc_id_key(&id);
            self.inner
                .pending_approvals
                .lock()
                .await
                .insert(key, request.clone());
            let params = request.get("params").cloned().unwrap_or(Value::Null);
            let approval = CodexApprovalRequest {
                id: id.clone(),
                method: method.clone(),
                thread_id: extract_thread_id(&params),
                turn_id: extract_turn_id(&params),
                message: format_approval_message(&method, &params),
            };
            if self.inner.approval_tx.send(approval).await.is_err() {
                self.inner
                    .pending_approvals
                    .lock()
                    .await
                    .remove(&rpc_id_key(&id));
                let _ = self
                    .respond(
                        id,
                        approval_response_for(&request, CodexApprovalDecision::Decline),
                    )
                    .await;
            }
            return;
        }
        match method.as_str() {
            "item/tool/requestUserInput" => {
                let _ = self.respond(id, json!({ "answers": {} })).await;
            }
            "mcpServer/elicitation/request" => {
                let _ = self
                    .respond(
                        id,
                        json!({ "action": "cancel", "content": null, "_meta": null }),
                    )
                    .await;
            }
            "item/tool/call" => {
                let _ = self
                    .respond(
                        id,
                        json!({
                            "contentItems": [{ "type": "inputText", "text": "Codex Claw does not support app-server initiated tool calls." }],
                            "success": false
                        }),
                    )
                    .await;
            }
            _ => {
                let _ = self
                    .respond_error(
                        id,
                        -32601,
                        &format!("Unsupported app-server request: {method}"),
                    )
                    .await;
            }
        }
    }

    async fn decline_pending_approvals_for_thread(&self, thread_id: &str, _reason: &str) {
        let mut to_decline = Vec::new();
        let mut approvals = self.inner.pending_approvals.lock().await;
        for (id, request) in approvals.iter() {
            let params = request.get("params").cloned().unwrap_or(Value::Null);
            if extract_thread_id(&params).as_deref() == Some(thread_id) {
                to_decline.push(id.clone());
            }
        }
        let requests: Vec<Value> = to_decline
            .into_iter()
            .filter_map(|id| approvals.remove(&id))
            .collect();
        drop(approvals);
        for request in requests {
            let id = request.get("id").cloned().unwrap_or(Value::Null);
            let _ = self
                .respond(
                    id,
                    approval_response_for(&request, CodexApprovalDecision::Decline),
                )
                .await;
        }
    }

    async fn clear_pending_approvals_for_thread(&self, thread_id: &str) {
        let mut approvals = self.inner.pending_approvals.lock().await;
        approvals.retain(|_, request| {
            let params = request.get("params").cloned().unwrap_or(Value::Null);
            extract_thread_id(&params).as_deref() != Some(thread_id)
        });
    }
}

fn add_optional(params: &mut Value, key: &str, value: Option<String>) {
    if let Some(value) = value {
        params[key] = json!(value);
    }
}

fn rpc_id_key(id: &Value) -> String {
    id.as_str()
        .map(ToString::to_string)
        .unwrap_or_else(|| id.to_string())
}

fn is_transient_reconnect_message(message: &str) -> bool {
    let trimmed = message.trim();
    let Some(rest) = trimmed.strip_prefix("Reconnecting") else {
        return false;
    };
    let rest = rest.trim_start();
    let Some(rest) = rest.strip_prefix("...").or_else(|| rest.strip_prefix('…')) else {
        return false;
    };
    let rest = rest.trim();
    let Some((attempt, total)) = rest.split_once('/') else {
        return false;
    };
    let Ok(attempt) = attempt.trim().parse::<u32>() else {
        return false;
    };
    let Ok(total) = total.trim().parse::<u32>() else {
        return false;
    };
    total > 0 && attempt < total
}

fn is_approval_request(method: &str) -> bool {
    matches!(
        method,
        "item/commandExecution/requestApproval"
            | "item/fileChange/requestApproval"
            | "item/permissions/requestApproval"
            | "applyPatchApproval"
            | "execCommandApproval"
    )
}

fn approval_response_for(request: &Value, decision: CodexApprovalDecision) -> Value {
    let accepted = matches!(decision, CodexApprovalDecision::Accept);
    let method = request
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or_default();
    match method {
        "item/permissions/requestApproval" if accepted => {
            let permissions = request
                .get("params")
                .and_then(|params| params.get("permissions"))
                .cloned()
                .unwrap_or_else(|| json!({}));
            json!({ "permissions": permissions, "scope": "turn", "strictAutoReview": false })
        }
        "item/permissions/requestApproval" => {
            json!({ "permissions": {}, "scope": "turn", "strictAutoReview": true })
        }
        "applyPatchApproval" | "execCommandApproval" => {
            json!({ "decision": if accepted { "approved" } else { "denied" } })
        }
        _ => json!({ "decision": if accepted { "accept" } else { "decline" } }),
    }
}

fn format_approval_message(method: &str, params: &Value) -> String {
    let mut lines = vec![
        "Codex 请求权限审批：".to_string(),
        format!("method: {method}"),
    ];
    push_optional(&mut lines, "cwd", get_string_at(params, &["cwd"]));
    push_optional(&mut lines, "reason", get_string_at(params, &["reason"]));
    push_optional(&mut lines, "command", format_command(params));
    push_optional(
        &mut lines,
        "files",
        get_array_at(params, &["files"]).map(|files| {
            if files.iter().all(Value::is_string) {
                files
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            } else {
                Value::Array(files.clone()).to_string()
            }
        }),
    );
    push_optional(
        &mut lines,
        "permissions",
        params.get("permissions").map(Value::to_string),
    );
    lines.push("1: accept 2: decline".to_string());
    lines.join("\n")
}

fn push_optional(lines: &mut Vec<String>, label: &str, value: Option<String>) {
    if let Some(value) = value.filter(|value| !value.is_empty()) {
        lines.push(format!("{label}: {value}"));
    }
}

fn format_command(params: &Value) -> Option<String> {
    get_array_at(params, &["command"]).map(|command| {
        if command.iter().all(Value::is_string) {
            command
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(" ")
        } else {
            Value::Array(command.clone()).to_string()
        }
    })
}

#[cfg(test)]
mod tests {
    use super::is_transient_reconnect_message;

    #[test]
    fn detects_transient_reconnect_messages() {
        assert!(is_transient_reconnect_message("Reconnecting... 2/5"));
        assert!(is_transient_reconnect_message(" Reconnecting... 4/5 "));
        assert!(is_transient_reconnect_message("Reconnecting… 1/3"));
    }

    #[test]
    fn rejects_terminal_or_unrelated_errors() {
        assert!(!is_transient_reconnect_message("Reconnecting... 5/5"));
        assert!(!is_transient_reconnect_message("Reconnecting failed"));
        assert!(!is_transient_reconnect_message(
            "Request failed with status 500"
        ));
    }
}
