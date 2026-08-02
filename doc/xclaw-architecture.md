# xclaw Architecture

`xclaw` is split into three consumers of one Rust business core:

```text
xclaw lib
  complete business runtime

xclaw cli
  terminal/debugging shell over the lib

app/native
  macOS shell over the lib through typed FFI
```

The app and CLI are peers. The app does not start or depend on the CLI.

## Runtime Ownership

The Rust library owns:

- configuration discovery
- home/state/log directory setup
- Codex app-server process lifecycle
- Weixin channel worker process lifecycle
- QR login event forwarding
- message routing
- thread store
- shutdown and cleanup

The runtime launches the locally installed Codex CLI as `codex app-server`.
It does not launch Codex.app. `CODEX_CLAW_CODEX_BIN` can override the CLI
binary; otherwise xclaw searches `PATH`, `$HOME/.local/bin`, and common
Homebrew locations.

The library does not rely on app UI state, socket commands, or CLI signals.

## Runtime API

The public Rust runtime is:

```rust
pub struct XClawRuntime;

impl XClawRuntime {
    pub fn new() -> Self;
    pub fn subscribe(&self) -> broadcast::Receiver<XClawEvent>;
    pub async fn state(&self) -> RuntimeState;
    pub async fn start(&self) -> anyhow::Result<()>;
    pub async fn stop(&self) -> anyhow::Result<()>;
    pub async fn wait_stopped(&self) -> anyhow::Result<()>;
}
```

`start()` starts the runtime in the background and returns after the service task
has been launched. Readiness, failure, and login progress are reported through
events.

`stop()` is idempotent and requests shutdown through an internal channel.

## Runtime States

```rust
pub enum RuntimeState {
    Created,
    Starting,
    Ready,
    Stopping,
    Stopped,
    Failed,
}
```

State transitions are emitted as `XClawEvent::RuntimeStatusChanged`.

## Events

Business and lifecycle events use typed Rust enums:

```rust
pub enum XClawEvent {
    RuntimeStatusChanged { state: RuntimeState },
    RuntimeReady,
    RuntimeStopping,
    RuntimeStopped,
    RuntimeFailed { message: String },

    ChannelLoginStarted { session_key: String, message: String },
    ChannelLoginQr { session_key: String, qrcode_url: String, message: String },
    ChannelLoginStatus { session_key: String, status: ChannelLoginStatus, message: Option<String> },
    ChannelLoginSucceeded { session_key: String, account_id: String },
    ChannelLoginFailed { session_key: String, error: String },
}
```

Diagnostic logs use `tracing`. User-visible business progress uses
`XClawEvent`. These are intentionally separate.

## CLI

The CLI links the library and is only a debugging shell:

```text
XClawRuntime::new()
subscribe events
start runtime
wait for Ctrl-C/SIGTERM
stop runtime
```

The CLI prints login QR links and status events to the terminal. This behavior
does not exist in the library itself.

## FFI

The app uses typed C ABI from `xclaw/src/ffi.rs` and `xclaw/include/xclaw.h`.
The FFI does not transport JSON.

Core functions:

```c
XClawHandle *xclaw_create(XClawEventCallback callback, void *user_data, XClawError **error_out);
bool xclaw_start(XClawHandle *handle, XClawError **error_out);
bool xclaw_stop(XClawHandle *handle, XClawError **error_out);
void xclaw_free(XClawHandle *handle);
const char *xclaw_error_message(const XClawError *error);
void xclaw_error_free(XClawError *error);
```

FFI guarantees:

- Rust panics do not intentionally cross the FFI boundary.
- callback strings are valid only during the callback call.
- callers must copy strings immediately.
- `xclaw_free` stops the runtime and releases the handle.

## App Integration

The macOS app loads `libxclaw.dylib` directly. It does not:

- start the `xclaw` CLI
- run `cargo metadata`
- locate an `xclaw` executable
- use `XCLAW_CONTROL_SOCKET`
- use Unix socket control messages

Development command:

```sh
cd /Users/rain/code/wechat-bot/xclaw
cargo build

cd /Users/rain/code/wechat-bot/app/native
XCLAW_LIB_PATH=/Users/rain/.cargo/target/debug/libxclaw.dylib swift run
```

## Login QR Flow

`wx-channel-wrapper` supports external QR display through login events. The
channel worker forwards flat login events to `xclaw`, and the runtime publishes
typed `XClawEvent` values.

Display responsibility:

- CLI prints QR links in the terminal.
- app receives `channel-login-qr` through FFI and can render it in UI.
- library owns the login state machine and credential persistence.
