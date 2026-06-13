use anyhow::Result;
use xclaw::{ChannelEvent, MessageEvent, RuntimeEvent, XClawRuntime};

#[tokio::main]
async fn main() {
    if let Err(err) = run().await {
        eprintln!("[xclaw] fatal: {err:?}");
        std::process::exit(1);
    }
}

async fn run() -> Result<()> {
    let runtime = XClawRuntime::new();
    let mut runtime_events = runtime.subscribe_runtime();
    let mut channel_events = runtime.subscribe_channel();
    let mut message_events = runtime.subscribe_message();

    tokio::spawn(async move {
        while let Ok(event) = runtime_events.recv().await {
            print_runtime_event(event);
        }
    });
    tokio::spawn(async move {
        while let Ok(event) = channel_events.recv().await {
            print_channel_event(event);
        }
    });
    tokio::spawn(async move {
        while let Ok(event) = message_events.recv().await {
            print_message_event(event);
        }
    });

    runtime.start().await?;
    shutdown_signal().await?;
    runtime.stop().await
}

fn print_runtime_event(event: RuntimeEvent) {
    match event {
        RuntimeEvent::StatusChanged { state } => {
            eprintln!("[xclaw] runtime status: {state:?}");
        }
        RuntimeEvent::Ready => {
            eprintln!("[xclaw] runtime ready");
        }
        RuntimeEvent::Stopping => {
            eprintln!("[xclaw] runtime stopping");
        }
        RuntimeEvent::Stopped => {
            eprintln!("[xclaw] runtime stopped");
        }
        RuntimeEvent::Failed { message } => {
            eprintln!("[xclaw] runtime failed: {message}");
        }
    }
}

fn print_channel_event(event: ChannelEvent) {
    match event {
        ChannelEvent::Ready {
            account_id,
            channel,
        } => {
            eprintln!(
                "[xclaw] Weixin channel ready: {account_id} baseUrl={} cdnBaseUrl={} enabled={} configured={} name={}",
                channel.base_url,
                channel.cdn_base_url,
                channel.enabled,
                channel.configured,
                channel.name.as_deref().unwrap_or("")
            );
        }
        ChannelEvent::LoginStarted { message, .. } => {
            eprintln!("[xclaw] {message}");
        }
        ChannelEvent::LoginQr {
            qrcode_url,
            message,
            ..
        } => {
            eprintln!("[xclaw] {message}");
            eprintln!("[xclaw] QR link: {qrcode_url}");
        }
        ChannelEvent::LoginStatus {
            status, message, ..
        } => {
            if let Some(message) = message {
                eprintln!("[xclaw] login status: {status:?} {message}");
            } else {
                eprintln!("[xclaw] login status: {status:?}");
            }
        }
        ChannelEvent::LoginSucceeded {
            account_id,
            channel,
            ..
        } => {
            eprintln!(
                "[xclaw] Weixin login succeeded: {account_id} baseUrl={} cdnBaseUrl={} enabled={} configured={} name={}",
                channel.base_url,
                channel.cdn_base_url,
                channel.enabled,
                channel.configured,
                channel.name.as_deref().unwrap_or("")
            );
        }
        ChannelEvent::LoginFailed { error, .. } => {
            eprintln!("[xclaw] Weixin login failed: {error}");
        }
    }
}

fn print_message_event(event: MessageEvent) {
    match event {
        MessageEvent::Recorded { message } => {
            eprintln!(
                "[xclaw] message recorded id={} kind={} sender={} recipient={}",
                message.id, message.kind, message.sender_id, message.recipient_id
            );
        }
    }
}

async fn shutdown_signal() -> Result<()> {
    #[cfg(unix)]
    {
        let mut sigterm =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
        tokio::select! {
            result = tokio::signal::ctrl_c() => result?,
            _ = sigterm.recv() => {},
        }
        Ok(())
    }

    #[cfg(not(unix))]
    {
        tokio::signal::ctrl_c().await?;
        Ok(())
    }
}
