//! Native terminal launch for saved sessions on macOS.
//!
//! Opening a session directory uses `open -a <App> <dir>` with argv only.
//! Resuming a session in Terminal.app or iTerm uses `osascript` with
//! `on run argv`, passing the POSIX single-quoted resume command as an argv
//! element so nothing is ever interpolated into AppleScript source. Ghostty
//! and WezTerm do not share a stable AppleScript resume API, so `resume: true`
//! opens their window in the session directory and returns `resumed: false`
//! for the UI to copy the resume command instead.
//!
//! The working directory always comes from a known session on disk, never from
//! the client request. Non-macOS hosts return HTTP 501 (not supported).

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use axum::Json;
use axum::extract::{Path as AxumPath, State};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::model::Agent;
use crate::{ApiError, AppState, bad, not_found};

const LAUNCH_TIMEOUT: Duration = Duration::from_secs(10);

/// Supported macOS terminal apps, in `"auto"` selection preference order.
pub const ALL_TERMINALS: &[TerminalId] = &[
    TerminalId::Iterm,
    TerminalId::Ghostty,
    TerminalId::Wezterm,
    TerminalId::Terminal,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TerminalId {
    Terminal,
    Iterm,
    Ghostty,
    Wezterm,
}

impl TerminalId {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "terminal" => Some(Self::Terminal),
            "iterm" => Some(Self::Iterm),
            "ghostty" => Some(Self::Ghostty),
            "wezterm" => Some(Self::Wezterm),
            _ => None,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Terminal => "terminal",
            Self::Iterm => "iterm",
            Self::Ghostty => "ghostty",
            Self::Wezterm => "wezterm",
        }
    }

    /// Application name passed to `open -a` and displayed in the UI.
    pub fn app_name(self) -> &'static str {
        match self {
            Self::Terminal => "Terminal",
            Self::Iterm => "iTerm",
            Self::Ghostty => "Ghostty",
            Self::Wezterm => "WezTerm",
        }
    }

    /// Application bundle directory name under macOS application folders.
    pub fn bundle_name(self) -> &'static str {
        match self {
            Self::Terminal => "Terminal.app",
            Self::Iterm => "iTerm.app",
            Self::Ghostty => "Ghostty.app",
            Self::Wezterm => "WezTerm.app",
        }
    }

    /// Whether this terminal supports safe direct command execution via AppleScript.
    pub fn supports_resume(self) -> bool {
        matches!(self, Self::Terminal | Self::Iterm)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaunchSpec {
    pub program: String,
    pub args: Vec<String>,
    pub app: TerminalId,
    pub app_name: &'static str,
    pub resumed: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct TerminalAppInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub installed: bool,
    pub supports_resume: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct TerminalAppsResponse {
    pub supported: bool,
    pub apps: Vec<TerminalAppInfo>,
}

#[derive(Debug, Default, Deserialize)]
pub struct OpenTerminalRequest {
    #[serde(default)]
    pub resume: bool,
    #[serde(default)]
    pub terminal: Option<String>,
}

/// Validate a session ID before placing it into a resume command.
/// Matches the web client rule: starts with ASCII alphanumeric, then ASCII
/// alphanumeric, `-`, or `_`.
pub fn validate_session_id(id: &str) -> Result<(), String> {
    let mut chars = id.chars();
    let Some(first) = chars.next() else {
        return Err("The session ID is empty.".to_string());
    };
    if !first.is_ascii_alphanumeric()
        || !chars.all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err("The session ID is not valid.".to_string());
    }
    Ok(())
}

/// Validate a session working directory before building arguments.
pub fn validate_cwd(cwd: &str) -> Result<(), String> {
    if !cwd.starts_with('/') || cwd.bytes().any(|b| b < 0x20 || b == 0x7f) {
        return Err("The session working directory is not a valid absolute path.".to_string());
    }
    Ok(())
}

/// Quote one literal POSIX shell argument, including embedded single quotes.
pub fn shell_quote(value: &str) -> Result<String, String> {
    if value.contains('\0') {
        return Err("Shell arguments cannot contain a null byte.".to_string());
    }
    Ok(format!("'{}'", value.replace('\'', "'\\''")))
}

/// Build the POSIX shell command to resume `agent` session `id` inside `cwd`.
pub fn resume_command(agent: Agent, id: &str, cwd: &str) -> Result<String, String> {
    validate_session_id(id)?;
    validate_cwd(cwd)?;
    let command = match agent {
        Agent::Claude => "claude --resume",
        Agent::Codex => "codex resume",
        Agent::Agy => "agy --conversation",
    };
    Ok(format!(
        "cd -- {} && {} {}",
        shell_quote(cwd)?,
        command,
        shell_quote(id)?
    ))
}

/// Check which supported macOS terminal bundles exist under `roots`.
pub fn installed_in(roots: &[PathBuf]) -> Vec<TerminalId> {
    ALL_TERMINALS
        .iter()
        .copied()
        .filter(|term| roots.iter().any(|root| root.join(term.bundle_name()).is_dir()))
        .collect()
}

/// Detect installed macOS terminal apps on the host. Always empty off macOS.
pub fn detect_installed() -> Vec<TerminalId> {
    if !cfg!(target_os = "macos") {
        return Vec::new();
    }
    let mut roots = vec![
        PathBuf::from("/Applications"),
        PathBuf::from("/System/Applications/Utilities"),
        PathBuf::from("/Applications/Utilities"),
        PathBuf::from("/Applications/Nix Apps"),
    ];
    if let Some(home) = std::env::var_os("HOME") {
        roots.push(PathBuf::from(home).join("Applications"));
    }
    installed_in(&roots)
}

/// Choose the concrete terminal app from the request override, config default,
/// and installed terminal list.
pub fn resolve_terminal(
    configured: &str,
    requested: Option<&str>,
    installed: &[TerminalId],
) -> Result<TerminalId, String> {
    let choice = requested
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| configured.trim());
    if choice.is_empty() || choice == "auto" {
        return ALL_TERMINALS
            .iter()
            .copied()
            .find(|term| installed.contains(term))
            .ok_or_else(|| {
                "No supported terminal app (Terminal, iTerm, Ghostty, WezTerm) was found."
                    .to_string()
            });
    }
    let Some(term) = TerminalId::parse(choice) else {
        return Err(format!("Unknown terminal app `{choice}`."));
    };
    if !installed.contains(&term) {
        return Err(format!(
            "{} is not installed on this machine.",
            term.app_name()
        ));
    }
    Ok(term)
}

/// Build the argv-only launch command for a macOS terminal app.
pub fn build_launch_command(
    app: TerminalId,
    cwd: &str,
    resume: Option<(Agent, &str)>,
) -> Result<LaunchSpec, String> {
    validate_cwd(cwd)?;
    if let Some((agent, id)) = resume {
        let cmd = resume_command(agent, id, cwd)?;
        if app.supports_resume() {
            let script: &[&str] = match app {
                TerminalId::Terminal => &[
                    "on run argv",
                    "set cmd to item 1 of argv",
                    "tell application \"Terminal\"",
                    "activate",
                    "do script cmd",
                    "end tell",
                    "end run",
                ],
                TerminalId::Iterm => &[
                    "on run argv",
                    "set cmd to item 1 of argv",
                    "tell application \"iTerm\"",
                    "activate",
                    "set newWindow to (create window with default profile)",
                    "tell current session of newWindow",
                    "write text cmd",
                    "end tell",
                    "end tell",
                    "end run",
                ],
                TerminalId::Ghostty | TerminalId::Wezterm => unreachable!(),
            };
            let mut args = Vec::with_capacity(script.len() * 2 + 2);
            for line in script {
                args.push("-e".to_string());
                args.push((*line).to_string());
            }
            args.push("--".to_string());
            args.push(cmd);
            return Ok(LaunchSpec {
                program: "osascript".to_string(),
                args,
                app,
                app_name: app.app_name(),
                resumed: true,
            });
        }
    }
    Ok(LaunchSpec {
        program: "open".to_string(),
        args: vec!["-a".to_string(), app.app_name().to_string(), cwd.to_string()],
        app,
        app_name: app.app_name(),
        resumed: false,
    })
}

/// Guard native terminal execution to macOS, returning a clear error otherwise.
pub fn ensure_supported(is_macos: bool) -> Result<(), String> {
    if is_macos {
        Ok(())
    } else {
        Err("Native terminal launch is only supported on macOS.".to_string())
    }
}

fn execute_launch(spec: &LaunchSpec) -> Result<(), String> {
    ensure_supported(cfg!(target_os = "macos"))?;
    let deadline = Instant::now() + LAUNCH_TIMEOUT;
    let mut child = Command::new(&spec.program)
        .args(&spec.args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Cannot run {}: {e}", spec.program))?;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => {
                let output = child
                    .wait_with_output()
                    .map_err(|e| format!("Cannot read {} output: {e}", spec.program))?;
                if output.status.success() {
                    return Ok(());
                }
                let detail = String::from_utf8_lossy(&output.stderr).trim().to_string();
                return Err(if detail.is_empty() {
                    format!("Could not open {}.", spec.app_name)
                } else {
                    format!("Could not open {}: {detail}", spec.app_name)
                });
            }
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("Opening {} timed out.", spec.app_name));
            }
        }
    }
}

/// Report whether native terminal launch is supported and which apps exist.
pub async fn apps() -> Json<TerminalAppsResponse> {
    let response = tokio::task::spawn_blocking(|| {
        let supported = cfg!(target_os = "macos");
        let installed = detect_installed();
        let apps = ALL_TERMINALS
            .iter()
            .copied()
            .map(|term| TerminalAppInfo {
                id: term.id(),
                name: term.app_name(),
                installed: installed.contains(&term),
                supports_resume: term.supports_resume(),
            })
            .collect();
        TerminalAppsResponse { supported, apps }
    })
    .await
    .unwrap_or(TerminalAppsResponse {
        supported: cfg!(target_os = "macos"),
        apps: Vec::new(),
    });
    Json(response)
}

/// Open a native terminal app in a known session's working directory.
pub async fn open_session(
    State(app): AppState,
    AxumPath((agent, id)): AxumPath<(Agent, String)>,
    body: Option<Json<OpenTerminalRequest>>,
) -> Result<Json<Value>, ApiError> {
    if let Err(msg) = ensure_supported(cfg!(target_os = "macos")) {
        return Err((StatusCode::NOT_IMPLEMENTED, msg));
    }
    let req = body.map(|Json(v)| v).unwrap_or_default();
    tokio::task::spawn_blocking(move || {
        validate_session_id(&id).map_err(bad)?;
        let session = app.store.find(agent, &id).ok_or_else(not_found)?;
        validate_cwd(&session.cwd).map_err(bad)?;
        if !Path::new(&session.cwd).is_dir() {
            return Err(bad(format!(
                "The directory `{}` does not exist.",
                session.cwd
            )));
        }
        let configured = app.config.get().terminal;
        let installed = detect_installed();
        let chosen =
            resolve_terminal(&configured, req.terminal.as_deref(), &installed).map_err(bad)?;
        let resume = if req.resume {
            Some((agent, id.as_str()))
        } else {
            None
        };
        let spec = build_launch_command(chosen, &session.cwd, resume).map_err(bad)?;
        execute_launch(&spec).map_err(bad)?;
        Ok(Json(json!({
            "ok": true,
            "app": spec.app,
            "name": spec.app_name,
            "resumed": spec.resumed,
        })))
    })
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT: AtomicU64 = AtomicU64::new(0);

    fn temp_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "switchboard-terminal-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn quotes_and_builds_resume_commands_for_each_agent() {
        assert_eq!(shell_quote("").unwrap(), "''");
        assert_eq!(shell_quote("a'b'c").unwrap(), "'a'\\''b'\\''c'");
        assert!(shell_quote("bad\0arg").is_err());

        let cwd = "/work/O'Brien & $(echo hi)";
        for (agent, expected_cmd) in [
            (Agent::Claude, "claude --resume"),
            (Agent::Codex, "codex resume"),
            (Agent::Agy, "agy --conversation"),
        ] {
            let cmd = resume_command(agent, "a0-b_1", cwd).unwrap();
            assert_eq!(
                cmd,
                format!("cd -- '/work/O'\\''Brien & $(echo hi)' && {expected_cmd} 'a0-b_1'")
            );
        }
    }

    #[test]
    fn rejects_invalid_session_ids_and_working_directories() {
        for bad_id in [
            "", "--last", "-x", "a/b", "a b", "a'b", "a;ls", "a\n", "../x",
        ] {
            assert!(
                validate_session_id(bad_id).is_err(),
                "expected `{bad_id}` to be rejected"
            );
        }
        assert!(validate_session_id("abc-123_XYZ").is_ok());

        for bad_cwd in ["", "relative", "~/app", "/app\0", "/app\ncmd", "/app\x1b"] {
            assert!(
                validate_cwd(bad_cwd).is_err(),
                "expected `{bad_cwd}` to be rejected"
            );
        }
        assert!(validate_cwd("/Users/dev/my project").is_ok());
    }

    #[test]
    fn builds_open_argv_for_directory_launch() {
        for (term, app_name) in [
            (TerminalId::Terminal, "Terminal"),
            (TerminalId::Iterm, "iTerm"),
            (TerminalId::Ghostty, "Ghostty"),
            (TerminalId::Wezterm, "WezTerm"),
        ] {
            let spec = build_launch_command(term, "/Users/dev/my repo", None).unwrap();
            assert_eq!(spec.program, "open");
            assert_eq!(spec.args, vec!["-a", app_name, "/Users/dev/my repo"]);
            assert!(!spec.resumed);
        }
    }

    #[test]
    fn builds_osascript_argv_for_terminal_and_iterm_resume_without_interpolation() {
        let cwd = "/tmp/quote\"and\\$(whoami)'dir";
        for (term, app_literal) in [
            (TerminalId::Terminal, "tell application \"Terminal\""),
            (TerminalId::Iterm, "tell application \"iTerm\""),
        ] {
            let spec = build_launch_command(term, cwd, Some((Agent::Codex, "sess_1"))).unwrap();
            assert_eq!(spec.program, "osascript");
            assert!(spec.resumed);
            let sep = spec.args.iter().position(|a| a == "--").unwrap();
            let script_args = &spec.args[..sep];
            let passed_cmd = &spec.args[sep + 1];
            assert!(script_args.iter().any(|a| a == app_literal));
            // Dynamic session data must live strictly in argv after `--`, never in `-e` lines.
            assert!(script_args.iter().all(|a| !a.contains("whoami")));
            assert!(script_args.iter().all(|a| !a.contains("sess_1")));
            assert_eq!(
                passed_cmd,
                &resume_command(Agent::Codex, "sess_1", cwd).unwrap()
            );
        }
    }

    #[test]
    fn falls_back_to_directory_open_for_ghostty_and_wezterm_resume() {
        for (term, app_name) in [
            (TerminalId::Ghostty, "Ghostty"),
            (TerminalId::Wezterm, "WezTerm"),
        ] {
            let spec =
                build_launch_command(term, "/Users/dev/app", Some((Agent::Claude, "id-1"))).unwrap();
            assert_eq!(spec.program, "open");
            assert_eq!(spec.args, vec!["-a", app_name, "/Users/dev/app"]);
            assert!(!spec.resumed);
        }
    }

    #[test]
    fn detects_and_resolves_installed_terminals() {
        let root = temp_dir();
        fs::create_dir_all(root.join("Terminal.app")).unwrap();
        fs::create_dir_all(root.join("Ghostty.app")).unwrap();
        // A regular file named iTerm.app is not an application bundle directory.
        fs::write(root.join("iTerm.app"), "not a bundle").unwrap();

        let installed = installed_in(&[root.clone()]);
        assert_eq!(installed, vec![TerminalId::Ghostty, TerminalId::Terminal]);

        // Auto picks the first installed app in preference order.
        assert_eq!(
            resolve_terminal("auto", None, &installed).unwrap(),
            TerminalId::Ghostty
        );
        // Explicit configured default overrides auto.
        assert_eq!(
            resolve_terminal("terminal", None, &installed).unwrap(),
            TerminalId::Terminal
        );
        // Request override beats config default.
        assert_eq!(
            resolve_terminal("terminal", Some("ghostty"), &installed).unwrap(),
            TerminalId::Ghostty
        );
        // Missing app and unknown app return clear errors.
        let missing = resolve_terminal("iterm", None, &installed).unwrap_err();
        assert!(missing.contains("iTerm is not installed"), "{missing}");
        let unknown = resolve_terminal("auto", Some("alacritty"), &installed).unwrap_err();
        assert!(unknown.contains("Unknown terminal app"), "{unknown}");
        let empty = resolve_terminal("auto", None, &[]).unwrap_err();
        assert!(empty.contains("No supported terminal app"), "{empty}");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn reports_clear_error_on_non_macos_and_rejects_bad_resume_id_for_fallback_apps() {
        assert!(ensure_supported(true).is_ok());
        let err = ensure_supported(false).unwrap_err();
        assert!(err.contains("only supported on macOS"), "{err}");
        assert!(
            build_launch_command(
                TerminalId::Ghostty,
                "/Users/dev/app",
                Some((Agent::Claude, "--bad"))
            )
            .is_err()
        );
    }
}
