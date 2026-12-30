use std::fs;

use crate::billing::{take_non_empty_token, AuthConfig};
use crate::clock::{epoch_ms_from_system_time, now_epoch_ms_string};
use crate::profile::{fixture_root, get_codex_auth_path};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};
use tokio::process::{Child, Command};

static LOGIN_CANCEL_REQUESTED: AtomicBool = AtomicBool::new(false);
pub(crate) const DEFAULT_LOGIN_TIMEOUT_SECONDS: u64 = 180;

#[cfg(windows)]
pub(crate) const CREATE_NO_WINDOW: u32 = 0x08000000;
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct StartCodexLoginResult {
    pub(crate) status: String,
    pub(crate) auth_json: Option<String>,
    pub(crate) changed_at: Option<String>,
    pub(crate) message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LoginCommandMode {
    Direct,
    Cmd,
    PowerShell,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LoginInvocation {
    pub(crate) program: String,
    pub(crate) args: Vec<String>,
    pub(crate) mode: LoginCommandMode,
}

#[derive(Debug, Clone)]
pub(crate) struct AuthSnapshot {
    pub(crate) modified: Option<SystemTime>,
    pub(crate) content: Option<String>,
}

pub(crate) fn get_auth_snapshot(path: &Path) -> Result<AuthSnapshot, String> {
    if !path.exists() {
        return Ok(AuthSnapshot {
            modified: None,
            content: None,
        });
    }

    let modified = fs::metadata(path).and_then(|meta| meta.modified()).ok();
    let content = fs::read_to_string(path).ok();

    Ok(AuthSnapshot { modified, content })
}

pub(crate) fn auth_snapshot_changed(previous: &AuthSnapshot, current: &AuthSnapshot) -> bool {
    if previous.modified != current.modified {
        return true;
    }
    previous.content != current.content
}

pub(crate) fn validate_login_auth_json(auth_json: &str) -> Result<(), String> {
    let auth: AuthConfig = serde_json::from_str(auth_json).map_err(|e| e.to_string())?;
    let tokens = auth
        .tokens
        .ok_or_else(|| "auth.json \u{7f3a}\u{5c11} tokens \u{5b57}\u{6bb5}".to_string())?;

    take_non_empty_token(tokens.id_token, "auth.json \u{7f3a}\u{5c11} id_token")?;
    take_non_empty_token(
        tokens.access_token,
        "auth.json \u{7f3a}\u{5c11} access_token",
    )?;
    take_non_empty_token(
        tokens.refresh_token,
        "auth.json \u{7f3a}\u{5c11} refresh_token",
    )?;
    take_non_empty_token(tokens.account_id, "auth.json \u{7f3a}\u{5c11} account_id")?;

    Ok(())
}

pub(crate) fn normalize_codex_command_input(codex_path: Option<String>) -> String {
    let value = codex_path.unwrap_or_default();
    let trimmed = value.trim();
    let normalized = match trimmed.as_bytes() {
        [first, middle @ .., last]
            if (*first == b'"' && *last == b'"') || (*first == b'\'' && *last == b'\'') =>
        {
            std::str::from_utf8(middle).unwrap_or(trimmed).trim()
        }
        _ => trimmed,
    };

    if normalized.is_empty() {
        "codex".to_string()
    } else {
        normalized.to_string()
    }
}

#[cfg(windows)]
pub(crate) fn resolve_command_candidates(command: &str) -> Vec<String> {
    if command.contains('\\') || command.contains('/') || command.contains(':') {
        return vec![command.to_string()];
    }

    let output = std::process::Command::new("where.exe")
        .arg(command)
        .output();
    let Ok(output) = output else {
        return vec![command.to_string()];
    };

    if !output.status.success() {
        return vec![command.to_string()];
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut candidates: Vec<String> = stdout
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| line.to_string())
        .collect();

    if candidates.is_empty() {
        candidates.push(command.to_string());
    }

    candidates
}

#[cfg(not(windows))]
pub(crate) fn resolve_command_candidates(command: &str) -> Vec<String> {
    vec![command.to_string()]
}

pub(crate) fn command_priority(candidate: &str) -> usize {
    let lower = candidate.to_ascii_lowercase();
    if lower.ends_with(".cmd") || lower.ends_with(".bat") || lower.ends_with(".com") {
        0
    } else if lower.ends_with(".exe") {
        1
    } else if lower.ends_with(".ps1") {
        2
    } else {
        3
    }
}

pub(crate) fn resolve_login_invocation(
    codex_path: Option<String>,
) -> Result<LoginInvocation, String> {
    let requested = normalize_codex_command_input(codex_path);
    let mut candidates = resolve_command_candidates(&requested);
    candidates.sort_by_key(|candidate| command_priority(candidate));

    let selected = candidates
        .first()
        .cloned()
        .ok_or_else(|| "未找到可用的 codex 命令".to_string())?;
    let selected_path = PathBuf::from(&selected);
    let lower = selected.to_ascii_lowercase();

    if lower.ends_with(".ps1") {
        return Ok(LoginInvocation {
            program: "powershell".to_string(),
            args: vec![
                "-NoLogo".to_string(),
                "-NoProfile".to_string(),
                "-ExecutionPolicy".to_string(),
                "Bypass".to_string(),
                "-File".to_string(),
                selected,
                "login".to_string(),
            ],
            mode: LoginCommandMode::PowerShell,
        });
    }

    if lower.ends_with(".cmd") || lower.ends_with(".bat") {
        return Ok(LoginInvocation {
            program: "cmd".to_string(),
            args: vec!["/C".to_string(), selected, "login".to_string()],
            mode: LoginCommandMode::Cmd,
        });
    }

    if selected_path.is_absolute() || selected.contains('\\') || selected.contains('/') {
        return Ok(LoginInvocation {
            program: selected,
            args: vec!["login".to_string()],
            mode: LoginCommandMode::Direct,
        });
    }

    Ok(LoginInvocation {
        program: selected,
        args: vec!["login".to_string()],
        mode: LoginCommandMode::Direct,
    })
}

pub(crate) fn build_login_command(invocation: &LoginInvocation) -> Command {
    let mut command = Command::new(&invocation.program);
    command.args(&invocation.args);
    command.stdin(std::process::Stdio::null());
    command.stdout(std::process::Stdio::null());
    command.stderr(std::process::Stdio::null());

    #[cfg(windows)]
    command.creation_flags(CREATE_NO_WINDOW);

    command
}

pub(crate) fn normalize_login_timeout_seconds(timeout_seconds: Option<u64>) -> u64 {
    match timeout_seconds {
        Some(0) | None => DEFAULT_LOGIN_TIMEOUT_SECONDS,
        Some(value) => value.max(30),
    }
}

pub(crate) async fn terminate_login_process(child: &mut Child) {
    if child.try_wait().ok().flatten().is_none() {
        let _ = child.kill().await;
    }
}

pub(crate) fn build_login_success_result(
    auth_json: String,
    changed_at: String,
) -> StartCodexLoginResult {
    StartCodexLoginResult {
        status: "success".to_string(),
        auth_json: Some(auth_json),
        changed_at: Some(changed_at),
        message: None,
    }
}

pub(crate) fn build_login_error_result(
    status: &str,
    message: impl Into<String>,
) -> StartCodexLoginResult {
    StartCodexLoginResult {
        status: status.to_string(),
        auth_json: None,
        changed_at: None,
        message: Some(message.into()),
    }
}

pub(crate) fn try_read_updated_auth(
    auth_path: &Path,
    baseline: &AuthSnapshot,
) -> Result<Option<StartCodexLoginResult>, String> {
    let current = get_auth_snapshot(auth_path)?;
    if !auth_snapshot_changed(baseline, &current) {
        return Ok(None);
    }

    let Some(content) = current.content else {
        return Ok(None);
    };

    match validate_login_auth_json(&content) {
        Ok(()) => {
            let changed_at = current
                .modified
                .and_then(epoch_ms_from_system_time)
                .map(|value| value.to_string())
                .unwrap_or_else(now_epoch_ms_string);
            Ok(Some(build_login_success_result(content, changed_at)))
        }
        Err(_) => Ok(None),
    }
}

// The CLI clears the previous grant before opening a login flow. Never point
// it at the live profile, even briefly or when the user cancels.
struct LoginHome(PathBuf);

impl LoginHome {
    fn create(parent: &Path) -> Result<Self, String> {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        let path = parent.join(format!(
            "login-{}-{}-{}",
            std::process::id(),
            crate::clock::now_epoch_ms_u64(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).map_err(|e| e.to_string())?;
        let home = Self(path);
        fs::write(
            home.0.join("config.toml"),
            r#"cli_auth_credentials_store = "file""#,
        )
        .map_err(|e| e.to_string())?;
        Ok(home)
    }

    fn command(&self, invocation: &LoginInvocation) -> Command {
        let mut command = build_login_command(invocation);
        command.env("CODEX_HOME", &self.0).kill_on_drop(true);
        command
    }
}

impl Drop for LoginHome {
    fn drop(&mut self) {
        if fs::remove_dir_all(&self.0).is_err() {
            log::warn!("Could not clean up temporary login directory");
        }
    }
}

fn commit_login(
    live: &Path,
    prior: Option<&[u8]>,
    result: StartCodexLoginResult,
) -> Result<StartCodexLoginResult, String> {
    let data = result.auth_json.as_deref().ok_or("登录信息缺失")?;
    validate_login_auth_json(data)?;
    crate::persistence::atomic_write(live, data.as_bytes(), prior)
        .map_err(|_| "当前登录已变化或无法写入，未覆盖原账号，请重试。".to_string())?;
    Ok(result)
}

#[tauri::command]
pub(crate) async fn start_codex_login(
    codex_path: Option<String>,
    timeout_seconds: Option<u64>,
) -> Result<StartCodexLoginResult, String> {
    if fixture_root()?.is_some() {
        return Err("真实账号登录已在隔离测试模式下禁用。".into());
    }
    LOGIN_CANCEL_REQUESTED.store(false, Ordering::SeqCst);
    let live = get_codex_auth_path()?;
    let prior = crate::persistence::read_optional(&live).map_err(|e| e.to_string())?;
    let home = LoginHome::create(&crate::profile::get_deck_dir()?)?;
    let auth_path = home.0.join("auth.json");
    let baseline = get_auth_snapshot(&auth_path)?;
    let invocation = resolve_login_invocation(codex_path)?;
    let timeout = Duration::from_secs(normalize_login_timeout_seconds(timeout_seconds));

    let mut child = home.command(&invocation).spawn().map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            format!(
                "未找到 Codex CLI，请检查设置中的命令路径：{}",
                invocation.program
            )
        } else {
            format!("启动 Codex 登录失败：{}", error)
        }
    })?;

    let started_at = Instant::now();
    loop {
        if LOGIN_CANCEL_REQUESTED.load(Ordering::SeqCst) {
            terminate_login_process(&mut child).await;
            LOGIN_CANCEL_REQUESTED.store(false, Ordering::SeqCst);
            return Ok(build_login_error_result(
                "cancelled",
                "已取消快速登录，停止等待授权".to_string(),
            ));
        }

        if let Some(result) = try_read_updated_auth(&auth_path, &baseline)? {
            terminate_login_process(&mut child).await;
            LOGIN_CANCEL_REQUESTED.store(false, Ordering::SeqCst);
            return commit_login(&live, prior.as_deref(), result);
        }

        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            if let Some(result) = try_read_updated_auth(&auth_path, &baseline)? {
                LOGIN_CANCEL_REQUESTED.store(false, Ordering::SeqCst);
                return commit_login(&live, prior.as_deref(), result);
            }

            let message = if status.success() {
                "Codex 登录进程已结束，但未检测到新的 auth.json".to_string()
            } else {
                match status.code() {
                    Some(code) => format!("Codex 登录进程异常结束，退出码：{}", code),
                    None => "Codex 登录进程已被终止".to_string(),
                }
            };

            LOGIN_CANCEL_REQUESTED.store(false, Ordering::SeqCst);
            return Ok(build_login_error_result("process_error", message));
        }

        if started_at.elapsed() >= timeout {
            terminate_login_process(&mut child).await;
            LOGIN_CANCEL_REQUESTED.store(false, Ordering::SeqCst);
            return Ok(build_login_error_result(
                "timeout",
                format!(
                    "在 {} 秒内未检测到新的 auth.json，请完成浏览器授权后重试",
                    timeout.as_secs()
                ),
            ));
        }

        tokio::time::sleep(Duration::from_millis(1000)).await;
    }
}

#[tauri::command]
pub(crate) fn cancel_codex_login() -> Result<(), String> {
    LOGIN_CANCEL_REQUESTED.store(true, Ordering::SeqCst);
    Ok(())
}

#[test]
fn isolated_login_preserves_previous_session_and_rejects_concurrent_changes() {
    let root = LoginHome::create(&std::env::temp_dir()).unwrap();
    let live = root.0.join("auth.json");
    let auth = |name: &str| {
        serde_json::json!({"tokens":{"account_id":name,
        "access_token":"test","refresh_token":"test","id_token":"test"}})
        .to_string()
    };
    let a = auth("a");
    let b = auth("b");
    fs::write(&live, &a).unwrap();
    let temp;
    {
        let home = LoginHome::create(&root.0).unwrap();
        temp = home.0.clone();
        let command = home.command(&resolve_login_invocation(None).unwrap());
        assert!(command
            .as_std()
            .get_envs()
            .any(|(k, v)| k == "CODEX_HOME" && v == Some(temp.as_os_str())));
        assert!(!temp.join("auth.json").exists());
    }
    assert!(!temp.exists());
    assert_eq!(fs::read_to_string(&live).unwrap(), a);
    let result = || build_login_success_result(b.clone(), "0".into());
    commit_login(&live, Some(a.as_bytes()), result()).unwrap();
    assert_eq!(fs::read_to_string(&live).unwrap(), b);
    fs::write(&live, auth("c")).unwrap();
    assert!(commit_login(&live, Some(a.as_bytes()), result()).is_err());
    assert_eq!(fs::read_to_string(&live).unwrap(), auth("c"));
}
