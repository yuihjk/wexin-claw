use std::{
    env, fs,
    path::{Path, PathBuf},
};

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

use anyhow::{Context, Result};

use crate::types::{AppPaths, AppServerMode, ClawConfig};

pub fn load_config() -> Result<(AppPaths, ClawConfig)> {
    let home = resolve_home();
    let paths = build_paths(home);
    ensure_home_layout(&paths)?;
    env::set_current_dir(&paths.home).context("failed to chdir to CODEX_CLAW_HOME")?;

    let config = ClawConfig {
        repo_root: resolve_repo_root()?,
        codex_bin: resolve_codex_cli_bin(),
        codex_app_server_mode: parse_app_server_mode(env_string(
            "CODEX_CLAW_CODEX_APP_SERVER_MODE",
        )),
        codex_daemon_start: env_bool("CODEX_CLAW_CODEX_DAEMON_START", false),
        turn_timeout_ms: env_u64("CODEX_CLAW_TURN_TIMEOUT_MS", 10 * 60_000),
        coalesce_ms: env_u64("CODEX_CLAW_COALESCE_MS", 1_500),
        max_pending_messages_per_sender: env_usize(
            "CODEX_CLAW_MAX_PENDING_MESSAGES_PER_SENDER",
            20,
        ),
        max_pending_chars_per_sender: env_usize("CODEX_CLAW_MAX_PENDING_CHARS_PER_SENDER", 8_000),
        max_reply_chars: env_usize("CODEX_CLAW_MAX_REPLY_CHARS", 1_500),
        codex_model: env_string("CODEX_CLAW_CODEX_MODEL"),
        codex_sandbox: parse_sandbox(env_string("CODEX_CLAW_CODEX_SANDBOX")),
        codex_approval_policy: env_string("CODEX_CLAW_CODEX_APPROVAL_POLICY"),
        codex_approvals_reviewer: parse_approvals_reviewer(env_string(
            "CODEX_CLAW_CODEX_APPROVALS_REVIEWER",
        )),
    };
    Ok((paths, config))
}

pub fn build_paths(home: String) -> AppPaths {
    AppPaths {
        channel: format!("{home}/channel"),
        channel_tmp: format!("{home}/channel/tmp"),
        channel_credentials: format!("{home}/channel/credentials"),
        history: format!("{home}/history"),
        workspace: format!("{home}/workspace"),
        state: format!("{home}/state"),
        logs: format!("{home}/logs"),
        home,
    }
}

fn ensure_home_layout(paths: &AppPaths) -> Result<()> {
    for dir in [
        &paths.home,
        &paths.channel,
        &paths.channel_tmp,
        &paths.channel_credentials,
        &paths.history,
        &paths.workspace,
        &paths.state,
        &paths.logs,
    ] {
        fs::create_dir_all(dir).with_context(|| format!("failed to create directory {dir}"))?;
    }
    Ok(())
}

fn resolve_home() -> String {
    if let Some(home) = env_string("CODEX_CLAW_HOME") {
        return absolutize(home);
    }
    let user_home = env::var("HOME").unwrap_or_else(|_| ".".to_string());
    absolutize(format!("{user_home}/.codex-claw"))
}

fn resolve_repo_root() -> Result<String> {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let root = manifest
        .parent()
        .context("xclaw manifest has no parent directory")?;
    Ok(root.to_string_lossy().to_string())
}

fn resolve_codex_cli_bin() -> String {
    let path_directories = env::var_os("PATH")
        .map(|value| env::split_paths(&value).collect::<Vec<_>>())
        .unwrap_or_default();
    let user_home = env::var_os("HOME").map(PathBuf::from);
    select_codex_cli_bin(
        env_string("CODEX_CLAW_CODEX_BIN"),
        &path_directories,
        user_home.as_deref(),
        is_executable_file,
    )
}

fn select_codex_cli_bin(
    explicit: Option<String>,
    path_directories: &[PathBuf],
    user_home: Option<&Path>,
    is_executable: impl Fn(&Path) -> bool,
) -> String {
    if let Some(explicit) = explicit {
        return explicit;
    }

    let path_candidates = path_directories
        .iter()
        .map(|directory| directory.join("codex"));
    let home_candidate = user_home.map(|home| home.join(".local/bin/codex"));
    let common_candidates = [
        PathBuf::from("/opt/homebrew/bin/codex"),
        PathBuf::from("/usr/local/bin/codex"),
    ];

    path_candidates
        .chain(home_candidate)
        .chain(common_candidates)
        .find(|candidate| is_executable(candidate))
        .map(|candidate| candidate.to_string_lossy().to_string())
        .unwrap_or_else(|| "codex".to_string())
}

fn is_executable_file(path: &Path) -> bool {
    let Ok(metadata) = fs::metadata(path) else {
        return false;
    };
    if !metadata.is_file() {
        return false;
    }

    #[cfg(unix)]
    {
        metadata.permissions().mode() & 0o111 != 0
    }

    #[cfg(not(unix))]
    {
        true
    }
}

fn absolutize(path: String) -> String {
    let path = PathBuf::from(path);
    if path.is_absolute() {
        path.to_string_lossy().to_string()
    } else {
        env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(path)
            .to_string_lossy()
            .to_string()
    }
}

fn env_string(name: &str) -> Option<String> {
    env::var(name)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn env_u64(name: &str, fallback: u64) -> u64 {
    env_string(name)
        .and_then(|value| value.parse::<u64>().ok())
        .filter(|value| *value > 0)
        .unwrap_or(fallback)
}

fn env_usize(name: &str, fallback: usize) -> usize {
    env_string(name)
        .and_then(|value| value.parse::<usize>().ok())
        .filter(|value| *value > 0)
        .unwrap_or(fallback)
}

fn env_bool(name: &str, fallback: bool) -> bool {
    match env_string(name).map(|value| value.to_ascii_lowercase()) {
        Some(value) if ["1", "true", "yes", "on"].contains(&value.as_str()) => true,
        Some(value) if ["0", "false", "no", "off"].contains(&value.as_str()) => false,
        _ => fallback,
    }
}

fn parse_app_server_mode(value: Option<String>) -> AppServerMode {
    if value.as_deref() == Some("proxy") {
        AppServerMode::Proxy
    } else {
        AppServerMode::Direct
    }
}

fn parse_sandbox(value: Option<String>) -> Option<String> {
    value
        .filter(|item| {
            ["read-only", "workspace-write", "danger-full-access"].contains(&item.as_str())
        })
        .or_else(|| Some("workspace-write".to_string()))
}

fn parse_approvals_reviewer(value: Option<String>) -> Option<String> {
    value
        .filter(|item| ["user", "auto_review"].contains(&item.as_str()))
        .or_else(|| Some("auto_review".to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_codex_cli_override_wins() {
        let resolved = select_codex_cli_bin(
            Some("custom-codex".to_string()),
            &[PathBuf::from("/path/bin")],
            Some(Path::new("/user")),
            |_| true,
        );
        assert_eq!(resolved, "custom-codex");
    }

    #[test]
    fn path_precedes_home_and_common_locations() {
        let expected = PathBuf::from("/path/bin/codex");
        let resolved = select_codex_cli_bin(
            None,
            &[PathBuf::from("/path/bin")],
            Some(Path::new("/user")),
            |candidate| candidate == expected,
        );
        assert_eq!(resolved, "/path/bin/codex");
    }

    #[test]
    fn home_local_bin_is_used_when_path_has_no_codex() {
        let expected = PathBuf::from("/user/.local/bin/codex");
        let resolved = select_codex_cli_bin(
            None,
            &[PathBuf::from("/path/bin")],
            Some(Path::new("/user")),
            |candidate| candidate == expected,
        );
        assert_eq!(resolved, "/user/.local/bin/codex");
    }

    #[test]
    fn unresolved_codex_cli_falls_back_to_command_name() {
        let resolved = select_codex_cli_bin(None, &[], None, |_| false);
        assert_eq!(resolved, "codex");
    }
}
