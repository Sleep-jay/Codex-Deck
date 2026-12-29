//! One optional, ephemeral Plus turn per five-hour window. Scheduling is local,
//! separate from imported account data, and never changes the desktop login.
use crate::{accounts::load_accounts_store_data, profile::get_app_data_dir};
use crate::{accounts::AccountSnapshot, clock::now_epoch_ms_u64};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tauri::{AppHandle, Emitter, Runtime};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{ChildStdin, ChildStdout, Command};

const WINDOW: u64 = 5 * 3600_000;
const MODEL: &str = "gpt-6-luna";
type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct Schedule {
    enabled: bool,
    workspace: String,
    next_ms: u64,
    last_attempt: u64,
    blocked_until_ms: u64,
    retry_ms: u64,
    note: String,
}

fn file_for(id: &str) -> Result<PathBuf> {
    crate::profile::validate_key(id)?;
    Ok(get_app_data_dir()?
        .join("five-hour")
        .join(format!("plan-{id}.json")))
}

fn read(path: &Path) -> Result<Schedule> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|_| "发送计划损坏，已暂停".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Schedule::default()),
        Err(_) => Err("读取发送计划失败".into()),
    }
}

fn persist(path: &Path, s: &Schedule) -> Result<()> {
    let prior = fs::read(path).ok();
    let body = serde_json::to_vec(s).map_err(|_| "发送计划编码失败")?;
    crate::persistence::atomic_write(path, &body, prior.as_deref())
        .map_err(|_| "无法保存发送计划".into())
}

fn lock(path: &Path) -> Result<fs::File> {
    fs::create_dir_all(path.parent().ok_or("无效的计划目录")?).map_err(|_| "无法打开计划目录")?;
    let mut open = fs::OpenOptions::new();
    open.write(true).create(true).truncate(false);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        open.share_mode(0);
    }
    open.open(path.with_extension("lock"))
        .map_err(|_| "正在处理该账号，请稍后查看".into())
}

fn account(id: &str) -> Result<AccountSnapshot> {
    load_accounts_store_data()?
        .accounts
        .into_iter()
        .find(|a| a.id == id)
        .ok_or_else(|| "账号已移除".into())
}
fn workspace(a: &AccountSnapshot) -> Result<&str> {
    a.account_info
        .account_id
        .as_deref()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "缺少工作区信息".into())
}
fn plus(a: &AccountSnapshot) -> bool {
    a.usage_info
        .as_ref()
        .and_then(|u| u.subscription.as_ref())
        .is_some_and(|s| s.status == "confirmed" && s.plan_type.as_deref() == Some("plus"))
}

#[tauri::command]
pub(super) fn five_hour_state(account_id: String) -> Result<Schedule> {
    let s = read(&file_for(&account_id)?)?;
    if !s.workspace.is_empty() && workspace(&account(&account_id)?)? != s.workspace {
        return Ok(Schedule::default());
    }
    Ok(s)
}

#[tauri::command]
pub(super) fn set_five_hour_auto(account_id: String, enabled: bool) -> Result<Schedule> {
    let path = file_for(&account_id)?;
    let _lock = lock(&path)?;
    let mut s = read(&path)?;
    if enabled {
        let a = account(&account_id)?;
        let key = workspace(&a)?;
        if !plus(&a) {
            return Err("请等待 Plus 状态确认".into());
        }
        if s.workspace != key {
            s = Schedule::default();
        }
        s.workspace = key.into();
        let reset = a
            .usage_info
            .as_ref()
            .and_then(|u| u.five_hour_limit.as_ref())
            .and_then(|l| l.reset_at_ms)
            .and_then(|t| u64::try_from(t).ok())
            .filter(|v| *v > now_epoch_ms_u64());
        let reset = reset.ok_or("还没有下次重置时间，请等用量同步后再开启")?;
        s.next_ms = reset.max(s.blocked_until_ms);
        s.retry_ms = 0;
    }
    s.enabled = enabled;
    persist(&path, &s)?;
    Ok(s)
}

// Only launch the installed, signed desktop CLI. Credentials go through stdin,
// never through arguments, the child environment or a copied auth.json.
async fn signed_cli() -> Result<PathBuf> {
    let bin = dirs::data_local_dir()
        .ok_or("无法定位 Codex")?
        .join("OpenAI/Codex/bin");
    let exe = fs::read_dir(bin)
        .map_err(|_| "请安装 Codex 桌面端")?
        .flatten()
        .map(|e| e.path().join("codex.exe"))
        .filter(|p| p.is_file())
        .max_by_key(|p| p.metadata().and_then(|m| m.modified()).ok())
        .ok_or("找不到 Codex 桌面端 CLI")?;
    let shell = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .ok_or("无法定位系统目录")?
        .join("System32/WindowsPowerShell/v1.0/powershell.exe");
    let mut check = Command::new(shell);
    #[cfg(windows)]
    check.creation_flags(crate::login::CREATE_NO_WINDOW);
    let status=check.env("DECK_CLI",&exe).args(["-NoProfile","-NonInteractive","-Command",
        r#"$s=Get-AuthenticodeSignature -LiteralPath $env:DECK_CLI; if ($s.Status -ne 'Valid' -or $s.SignerCertificate.GetNameInfo('SimpleName',$false) -ne 'OpenAI OpCo, LLC') { exit 1 }"#])
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).kill_on_drop(true)
        .status().await.map_err(|_|"无法验证 Codex 签名")?;
    if !status.success() {
        return Err("Codex 程序签名未通过验证".into());
    }
    Ok(exe)
}

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Rpc {
    input: ChildStdin,
    lines: Lines<BufReader<ChildStdout>>,
}
impl Rpc {
    async fn write(&mut self, v: Value) -> Result<()> {
        let mut line = serde_json::to_vec(&v).map_err(|_| "请求编码失败")?;
        line.push(b'\n');
        self.input
            .write_all(&line)
            .await
            .map_err(|_| "Codex 输入中断".into())
    }
    async fn next(&mut self) -> Result<Value> {
        let line = self
            .lines
            .next_line()
            .await
            .map_err(|_| "Codex 输出异常")?
            .ok_or("Codex 已退出")?;
        let v: Value = serde_json::from_str(&line).map_err(|_| "Codex 协议不匹配")?;
        if v.get("method").is_some() && v.get("id").is_some() {
            return Err("需要重新登录或额外授权，已停止".into());
        }
        Ok(v)
    }
    async fn call(&mut self, id: u32, method: &str, params: Value) -> Result<Value> {
        self.write(json!({"method":method,"id":id,"params":params}))
            .await?;
        loop {
            let v = self.next().await?;
            if v["id"] == id {
                return v
                    .get("result")
                    .cloned()
                    .ok_or_else(|| format!("Codex 未接受 {method} 请求"));
            }
        }
    }
}

fn window(info: &Value, key: &str) -> Result<(f64, Option<u64>)> {
    let r = &info["rateLimits"];
    if info["accountId"] != key || r["planType"] != "plus" {
        return Err("未能确认目标 Plus 账号".into());
    }
    if info["ordinaryUsageAllowed"] != true || r["spendControlReached"] == true {
        return Err("套餐额度尚未确认可用".into());
    }
    let w = ["primary", "secondary"]
        .into_iter()
        .map(|k| &r[k])
        .find(|w| w["windowDurationMins"] == 300)
        .ok_or("未提供五小时窗口")?;
    let used = w["usedPercent"]
        .as_f64()
        .filter(|v| (0.0..100.0).contains(v))
        .ok_or("五小时额度不可用")?;
    let next = w["resetsAt"]
        .as_u64()
        .and_then(|t| t.checked_mul(1000))
        .filter(|t| *t > now_epoch_ms_u64() && *t <= now_epoch_ms_u64() + WINDOW + 60_000);
    Ok((used, next))
}

async fn turn(rpc: &mut Rpc, id: &str, s: &mut Schedule, path: &Path, auto: bool) -> Result<()> {
    rpc.call(1,"initialize",json!({"clientInfo":{"name":"codex_deck","version":env!("CARGO_PKG_VERSION")},"capabilities":{"experimentalApi":true}})).await?;
    rpc.write(json!({"method":"initialized","params":{}}))
        .await?;
    let auth = crate::profile::read_account_auth(id.to_owned())?;
    let (token, key) =
        crate::billing::extract_auth_credentials(&auth).map_err(|_| "登录信息不可用")?;
    if key != s.workspace {
        return Err("工作区已变化，请重新设置".into());
    }
    let auth_result = rpc
        .call(
            2,
            "account/login/start",
            json!({"type":"chatgptAuthTokens","accessToken":token,"chatgptAccountId":key}),
        )
        .await?;
    if auth_result["type"] != "chatgptAuthTokens" {
        return Err("无法创建临时登录".into());
    }
    let info = rpc.call(3, "account/rateLimits/read", json!({})).await?;
    let (used, next) = window(&info, &key)?;
    if auto && used > 0.0 {
        s.next_ms = next.ok_or("等待下一次重置时间")?;
        s.note = "本周期已使用，自动跳过".into();
        return Ok(());
    }
    let start=rpc.call(4,"thread/start",json!({
        "ephemeral":true,"model":MODEL,"modelProvider":"openai","allowProviderModelFallback":false,
        "sandbox":"read-only","approvalPolicy":"never","config":{"model_reasoning_effort":"low","web_search":"disabled"},
        "developerInstructions":"Reply only with 1. Do not call tools or access files."
    })).await?;
    if start["model"] != MODEL
        || start["reasoningEffort"] != "low"
        || start["thread"]["ephemeral"] != true
    {
        return Err("Luna、低强度或临时会话未生效，未发送".into());
    }
    let thread = start["thread"]["id"].as_str().ok_or("缺少会话标识")?;
    if workspace(&account(id)?)? != key || crate::profile::read_account_auth(id.to_owned())? != auth
    {
        return Err("登录已变化，取消本次发送".into());
    }
    // Record before submitting. A timeout or restart cannot replay an uncertain turn.
    s.last_attempt = now_epoch_ms_u64();
    s.next_ms = next
        .filter(|t| *t > s.last_attempt + 3000)
        .unwrap_or(s.last_attempt + WINDOW);
    s.blocked_until_ms = s.next_ms;
    s.retry_ms = 0;
    s.note = "已提交，结果待确认".into();
    persist(path, s)?;
    let input = json!({
        "threadId": thread,
        "model": MODEL,
        "effort": "low",
        "input": [{"type": "text", "text": "1"}]
    });
    let reply = rpc.call(5, "turn/start", input).await?;
    let turn = reply["turn"]["id"].as_str().ok_or("未确认发送结果")?;
    loop {
        let v = rpc.next().await?;
        if v["method"] == "turn/completed"
            && v["params"]["threadId"] == thread
            && v["params"]["turn"]["id"] == turn
        {
            if v["params"]["turn"]["status"] != "completed" {
                return Err("本次请求未完成，不重复发送".into());
            }
            s.note = if auto {
                "自动发送完成"
            } else {
                "手动发送完成"
            }
            .into();
            return Ok(());
        }
    }
}

async fn run_cli(id: &str, s: &mut Schedule, path: &Path, auto: bool) -> Result<()> {
    let exe = tokio::time::timeout(Duration::from_secs(15), signed_cli())
        .await
        .map_err(|_| "签名检查超时")??;
    let dir = get_app_data_dir()?.join(format!(
        "ephemeral-{}-{}",
        std::process::id(),
        now_epoch_ms_u64()
    ));
    fs::create_dir(&dir).map_err(|_| "无法创建临时会话目录")?;
    let scratch = Scratch(dir);
    let mut cmd = Command::new(exe);
    cmd.args(["app-server", "--listen", "stdio://"])
        .current_dir(&scratch.0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    for (k, _) in std::env::vars_os() {
        if k.to_string_lossy()
            .to_ascii_uppercase()
            .starts_with("CODEX")
            || k.to_string_lossy()
                .to_ascii_uppercase()
                .starts_with("OPENAI")
        {
            cmd.env_remove(k);
        }
    }
    cmd.env("CODEX_HOME", &scratch.0);
    #[cfg(windows)]
    cmd.creation_flags(crate::login::CREATE_NO_WINDOW);
    let mut child = cmd.spawn().map_err(|_| "无法启动临时 Codex 进程")?;
    let mut rpc = Rpc {
        input: child.stdin.take().ok_or("缺少输入管道")?,
        lines: BufReader::new(child.stdout.take().ok_or("缺少输出管道")?).lines(),
    };
    let outcome = tokio::time::timeout(Duration::from_secs(90), turn(&mut rpc, id, s, path, auto))
        .await
        .unwrap_or_else(|_| Err("请求超时，未确认结果".into()));
    drop(rpc);
    if tokio::time::timeout(Duration::from_secs(3), child.wait())
        .await
        .is_err()
    {
        let _ = child.kill().await;
    }
    outcome
}

fn due(s: &Schedule, now: u64) -> bool {
    s.enabled && s.next_ms != 0 && now >= s.next_ms.saturating_add(3000) && now >= s.retry_ms
}

async fn execute(id: &str, auto: bool) -> Result<Schedule> {
    if crate::profile::fixture_root()?.is_some() {
        return Err("独立预览禁止发送".into());
    }
    let path = file_for(id)?;
    let _guard = lock(&path)?;
    let mut s = read(&path)?;
    let now = now_epoch_ms_u64();
    if auto && !due(&s, now) {
        return Ok(s);
    }
    let a = account(id)?;
    let key = workspace(&a)?;
    if auto
        && a.usage_info
            .as_ref()
            .and_then(|u| u.subscription.as_ref())
            .is_some_and(|p| p.status == "confirmed" && p.plan_type.as_deref() != Some("plus"))
    {
        s.enabled = false;
        s.note = "已不再是 Plus，自动发送已关闭".into();
        persist(&path, &s)?;
        return Ok(s);
    }
    if auto && key != s.workspace {
        return Err("目标账号已变化".into());
    }
    if !auto && !plus(&a) {
        return Err("需要已确认的 Plus 账号".into());
    }
    if now < s.blocked_until_ms {
        return Err("本周期已尝试发送，请等待下次重置".into());
    }
    s.workspace = key.into();
    let last = s.last_attempt;
    if let Err(reason) = run_cli(id, &mut s, &path, auto).await {
        s.note = reason.clone();
        if s.last_attempt == last {
            s.retry_ms = now + 300_000;
        } else {
            s.note.push_str("，本周期不再提交");
        }
        persist(&path, &s)?;
        return Err(s.note);
    }
    s.retry_ms = 0;
    persist(&path, &s)?;
    Ok(s)
}

async fn submit<R: Runtime>(app: &AppHandle<R>, id: String, auto: bool) -> Result<Schedule> {
    let result = execute(&id, auto).await;
    let _ = app.emit("five-hour-changed", &id);
    if result
        .as_ref()
        .is_ok_and(|s| s.last_attempt > 0 && s.note.ends_with("完成"))
    {
        if let Ok(mut store) = load_accounts_store_data() {
            store.accounts.retain(|a| a.id == id);
            let _ = crate::scheduler::refresh_accounts_usage_in_background(app, store).await;
        }
    }
    result
}

#[tauri::command]
pub(super) async fn send_five_hour(app: AppHandle, account_id: String) -> Result<Schedule> {
    submit(&app, account_id, false).await
}

pub(super) fn start<R: Runtime>(app: &AppHandle<R>) {
    if !matches!(crate::profile::fixture_root(), Ok(None)) {
        return;
    }
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(10)).await;
            let Ok(store) = load_accounts_store_data() else {
                continue;
            };
            for a in store.accounts {
                let Ok(path) = file_for(&a.id) else { continue };
                if !path.is_file() {
                    continue;
                }
                let Ok(s) = read(&path) else { continue };
                if due(&s, now_epoch_ms_u64()) && workspace(&a).ok() == Some(s.workspace.as_str()) {
                    let _ = submit(&handle, a.id, true).await;
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn disabled_before_boundary_and_restart_are_quiet() {
        let mut s = Schedule {
            next_ms: 10000,
            ..Default::default()
        };
        assert!(!due(&s, 30000));
        s.enabled = true;
        assert!(!due(&s, 12999));
        assert!(due(&s, 13000));
        s.last_attempt = 13000;
        s.next_ms = 13000 + WINDOW;
        let saved = serde_json::to_vec(&s).unwrap();
        let restored: Schedule = serde_json::from_slice(&saved).unwrap();
        assert!(!due(&restored, 20000));
        assert!(due(&restored, 16000 + WINDOW));
    }
    #[test]
    fn require_positive_permission_plus_account_and_five_hours() {
        let mut value = json!({"accountId":"a","ordinaryUsageAllowed":true,
         "rateLimits":{"planType":"plus","primary":{"usedPercent":0,"windowDurationMins":300}}});
        assert_eq!(window(&value, "a").unwrap().0, 0.0);
        assert!(window(&value, "b").is_err());
        value["ordinaryUsageAllowed"] = Value::Null;
        assert!(window(&value, "a").is_err());
        value["ordinaryUsageAllowed"] = true.into();
        value["rateLimits"]["planType"] = "free".into();
        assert!(window(&value, "a").is_err());
        value["rateLimits"]["planType"] = "plus".into();
        value["rateLimits"]["primary"]["windowDurationMins"] = 10080.into();
        assert!(window(&value, "a").is_err());
    }
}
