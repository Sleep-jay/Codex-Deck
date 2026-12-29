//! Desktop lifecycle for an account switch. We never start or kill a CLI process.
//! The registered MSIX entry may be ChatGPT.exe, even when the package is Codex.
use crate::persistence::{atomic_write, read_optional};
use serde::Serialize;
#[cfg(test)]
use std::fs;
use std::io;

use std::sync::Mutex;

static SWITCH: Mutex<()> = Mutex::new(());

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SwitchResult {
    app_restarted: bool,
    cli_restarted: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    warning: Option<String>,
}

#[cfg(windows)]
fn desktop_operation(operation: &'static str) -> Result<String, String> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    if crate::profile::fixture_root()?.is_some() {
        return Err("隔离测试模式不会重启真实桌面应用。".into());
    }
    // This is a closed list of compile-time names; never interpolate user data.
    let command = match operation {
        "prepare" => "Prepare",
        "launch" => "Launch",
        _ => return Err("未知桌面操作。".into()),
    };
    let ps = std::env::var_os("SystemRoot")
        .map(std::path::PathBuf::from)
        .ok_or("无法定位 Windows 系统目录。")?
        .join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let script = format!(
        "& {{\n{}\n}} -Operation {command}",
        include_str!("desktop.ps1")
    );
    let mut helper = Command::new(ps)
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(crate::login::CREATE_NO_WINDOW)
        .spawn()
        .map_err(|_| "无法运行 Windows 桌面检测。")?;
    let started = Instant::now();
    let deadline = Duration::from_secs(70);
    while helper
        .try_wait()
        .map_err(|_| "无法确认桌面状态。")?
        .is_none()
    {
        if started.elapsed() >= deadline {
            // Only our own helper; never terminate a Codex/ChatGPT process.
            let _ = helper.kill();
            let _ = helper.wait();
            return Err("桌面操作超时，请检查 Codex / ChatGPT 窗口。".into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let output = helper
        .wait_with_output()
        .map_err(|_| "无法确认桌面状态。")?;
    let code = String::from_utf8_lossy(&output.stdout);
    let code = code.trim();
    if output.status.success() {
        return Ok(code.to_owned());
    }
    Err(match code {
        "not-installed" => "未找到已注册的 Codex / ChatGPT 桌面应用，请检查 Microsoft Store 安装。",
        "unknown-manifest" => "已找到 Codex / ChatGPT，但无法确认桌面主入口，未自动重启。",
        "cannot-identify" => "无法安全识别桌面主进程，请手动退出 Codex / ChatGPT 后重试。",
        "close-declined" => "桌面端尚未退出。请保存工作并从托盘退出 Codex / ChatGPT 后重试。",
        "already-open" => "桌面端已被其他操作打开，请手动重启确认。",
        "not-verified" => "未检测到新的桌面窗口，请从开始菜单打开 Codex / ChatGPT。",
        _ => "无法完成桌面操作，请检查 Codex / ChatGPT 窗口。",
    }
    .to_string())
}

#[cfg(not(windows))]
fn desktop_operation(_: &'static str) -> Result<String, String> {
    Err("自动重启桌面端仅支持 Windows。".into())
}

// A negative result means the account was not changed. A failure to bring up
// a window after commit is a warning, not an invitation to switch again.
fn apply_switch(
    restart: bool,
    operation: impl Fn(&'static str) -> Result<String, String>,
    commit: impl FnOnce() -> Result<(), String>,
) -> Result<SwitchResult, String> {
    let stopped = if restart {
        match operation("prepare")
            .map_err(|msg| format!("未切换账号：{msg}"))?
            .as_str()
        {
            "stopped" => true,
            "closed" => false,
            _ => return Err("未切换账号：无法确认原桌面端已退出。".into()),
        }
    } else {
        false
    };

    if let Err(error) = commit() {
        if stopped && operation("launch").as_deref() != Ok("started") {
            return Err(format!("{error} 请手动重新打开原桌面应用。"));
        }
        return Err(error);
    }

    let warning = if restart {
        match operation("launch") {
            Ok(code) if code == "started" => None,
            Ok(_) => Some("账号已切换，但无法确认桌面应用是否已打开。".to_string()),
            Err(message) => Some(format!("账号已切换。{message}")),
        }
    } else {
        None
    };
    Ok(SwitchResult {
        app_restarted: restart && warning.is_none(),
        cli_restarted: false,
        warning,
    })
}

pub(crate) fn switch(account_id: &str, restart: bool) -> Result<SwitchResult, String> {
    let _guard = SWITCH
        .try_lock()
        .map_err(|_| "已有切换任务进行中，请稍后重试。")?;
    if restart && crate::profile::fixture_root()?.is_some() {
        return Err("隔离测试模式已禁用真实桌面重启，未切换账号。".into());
    }
    if account_id.is_empty()
        || !account_id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
    {
        return Err("账号标识无效。".into());
    }
    let store = crate::accounts::load_accounts_store_data()?;
    let account = store
        .accounts
        .iter()
        .find(|v| v.id == account_id)
        .ok_or("目标账号不存在。")?;
    let target = crate::profile::read_account_auth(account.id.clone())
        .map_err(|_| "目标账号登录信息不可用。")?;
    crate::login::validate_login_auth_json(&target)
        .map_err(|_| "目标账号登录信息不完整，请重新登录。")?;
    let auth: crate::billing::AuthConfig =
        serde_json::from_str(&target).map_err(|_| "目标账号格式错误。")?;
    if let Some(expected) = account
        .account_info
        .account_id
        .as_deref()
        .filter(|v| !v.is_empty())
    {
        let actual = auth.tokens.and_then(|tokens| tokens.account_id);
        if actual.as_deref() != Some(expected) {
            return Err("登录信息与所选账号不符，请重新登录。".into());
        }
    }
    let path = crate::profile::get_codex_auth_path()?;
    let prior = read_optional(&path).map_err(|_| "无法读取原登录状态，未切换账号。")?;
    apply_switch(restart, desktop_operation, || {
        let current_target = crate::profile::read_account_auth(account.id.clone())
            .map_err(|_| "目标账号已不可用，未切换账号。")?;
        if current_target != target {
            return Err("目标账号已更新，未切换账号，请重试。".into());
        }
        atomic_write(&path, target.as_bytes(), prior.as_deref()).map_err(|e| {
            if e.kind() == io::ErrorKind::WouldBlock {
                "原登录状态已更新，未切换账号，请重试。".to_owned()
            } else {
                "无法保存登录状态，请检查文件权限或占用情况。".to_owned()
            }
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn restart_surrounds_commit_and_never_touches_cli() {
        for state in ["closed", "stopped"] {
            let calls = RefCell::new(Vec::new());
            let result = apply_switch(
                true,
                |action| {
                    calls.borrow_mut().push(action);
                    Ok(if action == "prepare" {
                        state
                    } else {
                        "started"
                    }
                    .into())
                },
                || {
                    calls.borrow_mut().push("commit");
                    Ok(())
                },
            )
            .unwrap();
            assert_eq!(calls.into_inner(), ["prepare", "commit", "launch"]);
            assert!(result.app_restarted && !result.cli_restarted && result.warning.is_none());
        }
    }

    #[test]
    fn declined_close_does_not_change_account() {
        let error = apply_switch(
            true,
            |_| Err("close-declined".into()),
            || panic!("must not write"),
        )
        .unwrap_err();
        assert!(error.contains("close-declined"));
    }

    #[test]
    fn restore_only_a_previously_running_desktop_on_commit_failure() {
        for state in ["closed", "stopped"] {
            let calls = RefCell::new(Vec::new());
            let result = apply_switch(
                true,
                |action| {
                    calls.borrow_mut().push(action);
                    Ok(if action == "prepare" {
                        state
                    } else {
                        "started"
                    }
                    .into())
                },
                || Err("write failed".into()),
            );
            assert!(result.is_err());
            assert_eq!(calls.borrow().len(), if state == "closed" { 1 } else { 2 });
        }
    }

    #[test]
    fn failure_after_commit_is_a_warning_and_never_claims_success() {
        let result = apply_switch(
            true,
            |action| match action {
                "prepare" => Ok("stopped".into()),
                _ => Err("not-verified".into()),
            },
            || Ok(()),
        )
        .unwrap();
        assert!(result.warning.unwrap().contains("not-verified"));
        assert!(!result.app_restarted);
    }

    #[test]
    fn disabled_restart_never_touches_the_desktop() {
        let result = apply_switch(false, |_| panic!("must not touch desktop"), || Ok(())).unwrap();
        assert!(!result.app_restarted && result.warning.is_none());
    }

    #[test]
    fn atomic_file_change_refuses_stale_overwrite_and_cleans_up() {
        let dir = std::env::temp_dir().join(format!(
            "deck-switch-{}-{}",
            std::process::id(),
            crate::clock::now_epoch_ms_u64()
        ));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("test.txt");
        atomic_write(&path, b"first", None).unwrap();
        atomic_write(&path, b"second", Some(b"first")).unwrap();
        assert_eq!(
            atomic_write(&path, b"third", Some(b"first"))
                .unwrap_err()
                .kind(),
            io::ErrorKind::WouldBlock
        );
        assert_eq!(fs::read(&path).unwrap(), b"second");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
