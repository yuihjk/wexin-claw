use std::sync::OnceLock;

use tracing_subscriber::{EnvFilter, fmt, layer::SubscriberExt, util::SubscriberInitExt};

static LOG_GUARD: OnceLock<tracing_appender::non_blocking::WorkerGuard> = OnceLock::new();

pub fn init_tracing(log_dir: &str) {
    let file_appender = tracing_appender::rolling::daily(log_dir, "codex-claw.log");
    let (file_writer, guard) = tracing_appender::non_blocking(file_appender);
    let _ = LOG_GUARD.set(guard);

    let env_filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| {
        if std::env::var("CODEX_CLAW_DEBUG").ok().as_deref() == Some("1") {
            EnvFilter::new("debug")
        } else {
            EnvFilter::new("info")
        }
    });

    let stdout_layer = fmt::layer()
        .json()
        .with_writer(std::io::stdout)
        .with_target(false);
    let file_layer = fmt::layer()
        .json()
        .with_writer(file_writer)
        .with_target(false)
        .with_ansi(false);

    let _ = tracing_subscriber::registry()
        .with(env_filter)
        .with(stdout_layer)
        .with(file_layer)
        .try_init();
}
