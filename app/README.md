# xclaw Desktop App

This directory contains the macOS desktop wrapper for `xclaw`.

## Architecture

The native app embeds `xclaw` through the Rust library FFI. It does not start the
`xclaw` CLI binary, does not use a Unix Domain Socket control server, and does
not run `cargo metadata` at runtime.

See [../doc/xclaw-architecture.md](../doc/xclaw-architecture.md) for the full
lib/CLI/app architecture.

## Layout

- `native/`: SwiftUI app with `WKWebView` and `libxclaw` FFI loading.
- `web/`: SolidJS UI built with Vite and pnpm.

## Development

Install and authenticate the Codex CLI first. xclaw starts it as
`codex app-server`; set `CODEX_CLAW_CODEX_BIN` only when automatic discovery
cannot find the desired CLI binary. Codex.app is not launched or required.

Build the Rust library first:

```sh
cd /Users/rain/code/wechat-bot/xclaw
cargo build
```

This produces the development dynamic library at:

```text
/Users/rain/.cargo/target/debug/libxclaw.dylib
```

Start the web UI:

```sh
cd /Users/rain/code/wechat-bot
pnpm --filter web dev --host 127.0.0.1
```

Run the native app:

```sh
cd /Users/rain/code/wechat-bot/app/native
XCLAW_LIB_PATH=/Users/rain/.cargo/target/debug/libxclaw.dylib swift run
```

The native app loads `http://127.0.0.1:5173/` by default. Override it with:

```sh
XCLAW_WEB_URL=http://127.0.0.1:5173/ \
XCLAW_LIB_PATH=/Users/rain/.cargo/target/debug/libxclaw.dylib \
swift run
```

## Library Loading

`app/native` resolves `libxclaw.dylib` in this order:

1. `XCLAW_LIB_PATH`
2. `Bundle.main/libxclaw.dylib`
3. `Bundle.main/Frameworks/libxclaw.dylib`
4. `/Users/rain/.cargo/target/debug/libxclaw.dylib`

Packaged builds should bundle `libxclaw.dylib` or an XCFramework-derived binary
inside the app bundle. The app must not depend on the `xclaw` CLI executable.

## Native Events

Rust sends typed FFI events to Swift. Swift copies event data immediately and
forwards them to the web shell through:

```js
window.__xclawNativeEvent?.({ type, payload })
```

Current event names include:

- `runtime-status`
- `runtime-ready`
- `runtime-stopping`
- `runtime-stopped`
- `runtime-failed`
- `channel-login-started`
- `channel-login-qr`
- `channel-login-status`
- `channel-login-succeeded`
- `channel-login-failed`

The web UI remains a shell. Business state and login flow are owned by `xclaw`
lib, not by the app.
