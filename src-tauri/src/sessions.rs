use crate::accounts::load_accounts_store_data;
use crate::billing::get_current_auth_account_id;
use crate::clock::{
    epoch_ms_from_system_time, normalize_unix_timestamp_ms, now_epoch_ms_string, now_epoch_ms_u64,
};
use crate::profile::{get_codex_auth_path, profile_home};
use crate::quotas::{validate_used_percent, UsageData};
use crate::scheduler::refresh_accounts_usage_in_background;
use crate::session_index::{bind_session_file_to_current_auth, get_latest_bound_session_path};
use crate::session_sync;
use notify::{EventKind, RecursiveMode, Watcher};
use serde::Deserialize;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Runtime};

// ==================== 用量解析相关结构 ====================

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
pub(crate) struct RateLimitEntry {
    pub(crate) used_percent: f64,
    pub(crate) window_minutes: u32,
    pub(crate) resets_at: i64,
}

#[derive(Debug, Deserialize)]
pub(crate) struct RateLimits {
    pub(crate) primary: Option<RateLimitEntry>,
    pub(crate) secondary: Option<RateLimitEntry>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct EventMsg {
    #[serde(rename = "type")]
    pub(crate) msg_type: String,
    pub(crate) payload: Option<serde_json::Value>,
}

/// 获取 codex sessions 目录路径
pub(crate) fn get_codex_sessions_dir() -> Result<PathBuf, String> {
    Ok(profile_home()?.join(".codex").join("sessions"))
}

pub(crate) fn start_session_watcher<R: Runtime>(app: &AppHandle<R>) {
    let sessions_dir = match get_codex_sessions_dir() {
        Ok(dir) => dir,
        Err(err) => {
            log::warn!("Failed to resolve sessions dir: {}", err);
            return;
        }
    };

    if !sessions_dir.exists() {
        log::warn!("Sessions directory not found for watcher");
        return;
    }

    // Keep the newest snapshot even when the network is slower than session writes.
    let (hints, mut pending) = tokio::sync::watch::channel::<Option<session_sync::Hint>>(None);
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut next = Instant::now();
        while pending.changed().await.is_ok() {
            let wait = next
                .saturating_duration_since(Instant::now())
                .max(Duration::from_millis(500));
            tokio::time::sleep(wait).await;
            let Some(hint) = pending.borrow_and_update().clone() else {
                continue;
            };
            let Ok(mut store) = load_accounts_store_data() else {
                continue;
            };
            if store.config.auto_refresh_interval == Some(0) {
                continue;
            }
            let Ok(auth) = get_current_auth_account_id() else {
                continue;
            };
            let now = now_epoch_ms_u64();
            store
                .accounts
                .retain(|account| hint.needs_sync(account, &auth, now));
            if store.accounts.len() != 1 {
                continue;
            }
            next = Instant::now() + Duration::from_secs(8);
            if refresh_accounts_usage_in_background(&handle, store)
                .await
                .is_err()
            {
                log::debug!("用量变化同步未完成，等待下一轮校准。");
            }
        }
    });
    let handle = app.clone();
    std::thread::spawn(move || {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut watcher = match notify::recommended_watcher(move |res| {
            let _ = tx.send(res);
        }) {
            Ok(w) => w,
            Err(err) => {
                log::error!("Failed to start watcher: {}", err);
                return;
            }
        };

        if let Err(err) = watcher.watch(&sessions_dir, RecursiveMode::Recursive) {
            log::error!("Failed to watch sessions dir: {}", err);
            return;
        }

        let auth_path = get_codex_auth_path().ok();
        if let Some(parent) = auth_path.as_ref().and_then(|p| p.parent()) {
            let _ = watcher.watch(parent, RecursiveMode::NonRecursive);
        }
        let mut last_hint = None;
        for res in rx {
            let event = match res {
                Ok(ev) => ev,
                Err(_) => continue,
            };

            if !matches!(event.kind, EventKind::Create(_) | EventKind::Modify(_)) {
                continue;
            }

            for path in event.paths {
                if auth_path.as_ref() == Some(&path) {
                    let _ = handle.emit("codex-login-changed", ());
                    continue;
                }
                if path.starts_with(&sessions_dir)
                    && path.extension().is_some_and(|ext| ext == "jsonl")
                {
                    if let Some(hint) = session_sync::read_tail(&path) {
                        if last_hint.as_ref() != Some(&hint) {
                            last_hint = Some(hint.clone());
                            let _ = hints.send(Some(hint));
                        }
                    }
                    if let Err(err) = bind_session_file_to_current_auth(&path) {
                        log::debug!("Bind session skipped: {}", err);
                    }
                }
            }
        }
    });
}

/// 查找最新的 session 日志文件
pub(crate) fn find_latest_session_file() -> Result<PathBuf, String> {
    let sessions_dir = get_codex_sessions_dir()?;

    if !sessions_dir.exists() {
        return Err("Sessions directory not found".to_string());
    }

    let mut all_files: Vec<PathBuf> = Vec::new();

    // 递归遍历 sessions 目录查找所有 .jsonl 文件
    fn collect_jsonl_files(dir: &PathBuf, files: &mut Vec<PathBuf>) -> std::io::Result<()> {
        if dir.is_dir() {
            for entry in fs::read_dir(dir)? {
                let entry = entry?;
                let path = entry.path();
                if path.is_dir() {
                    collect_jsonl_files(&path, files)?;
                } else if path.extension().map_or(false, |ext| ext == "jsonl") {
                    files.push(path);
                }
            }
        }
        Ok(())
    }

    collect_jsonl_files(&sessions_dir, &mut all_files)
        .map_err(|e| format!("Failed to read sessions directory: {}", e))?;

    if all_files.is_empty() {
        return Err("No session files found".to_string());
    }

    // 按修改时间排序，获取最新的
    all_files.sort_by(|a, b| {
        let a_time = fs::metadata(a).and_then(|m| m.modified()).ok();
        let b_time = fs::metadata(b).and_then(|m| m.modified()).ok();
        b_time.cmp(&a_time)
    });

    Ok(all_files[0].clone())
}

/// 从 JSONL 文件中解析最新的 rate_limits 信息
pub(crate) fn parse_rate_limits_from_file(file_path: &PathBuf) -> Result<UsageData, String> {
    let file = fs::File::open(file_path).map_err(|e| format!("Failed to open file: {}", e))?;

    let reader = BufReader::new(file);
    let mut latest_rate_limits: Option<RateLimits> = None;

    // 读取所有行，找到最后一个有效的 rate_limits
    for line in reader.lines() {
        let line = match line {
            Ok(l) => l,
            Err(_) => continue,
        };

        if line.is_empty() {
            continue;
        }

        // 尝试解析 JSON
        let event: EventMsg = match serde_json::from_str(&line) {
            Ok(e) => e,
            Err(_) => continue,
        };

        // 检查是否是 token_count 类型的事件
        if event.msg_type == "event_msg" || event.msg_type == "token_count" {
            if let Some(payload) = event.payload {
                // 尝试从 payload 中提取 rate_limits
                if let Some(rate_limits) = payload.get("rate_limits") {
                    if let Ok(rl) = serde_json::from_value::<RateLimits>(rate_limits.clone()) {
                        latest_rate_limits = Some(rl);
                    }
                }
            }
        }
    }

    let rate_limits =
        latest_rate_limits.ok_or_else(|| "No rate limits found in session file".to_string())?;

    // 转换为 UsageData
    let primary = rate_limits
        .primary
        .ok_or_else(|| "No primary rate limit found".to_string())?;
    let secondary = rate_limits
        .secondary
        .ok_or_else(|| "No secondary rate limit found".to_string())?;

    let primary_used = validate_used_percent(primary.used_percent)?;
    let secondary_used = validate_used_percent(secondary.used_percent)?;
    let five_hour_reset_ms = normalize_unix_timestamp_ms(primary.resets_at)?;
    let weekly_reset_ms = normalize_unix_timestamp_ms(secondary.resets_at)?;
    let last_updated = fs::metadata(file_path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(epoch_ms_from_system_time)
        .map(|ms| ms.to_string())
        .unwrap_or_else(now_epoch_ms_string);

    Ok(UsageData {
        five_hour_percent_left: Some(100.0 - primary_used),
        five_hour_reset_time_ms: Some(five_hour_reset_ms),
        weekly_percent_left: Some(100.0 - secondary_used),
        weekly_reset_time_ms: Some(weekly_reset_ms),
        code_review_percent_left: None,
        code_review_reset_time_ms: None,
        last_updated,
        source_file: Some(file_path.to_string_lossy().to_string()),
    })
}

/// 获取账号的用量信息（通过解析本地 session 日志）
#[tauri::command]
pub(crate) fn get_usage_from_sessions() -> Result<UsageData, String> {
    let latest_file = find_latest_session_file()?;
    parse_rate_limits_from_file(&latest_file)
}

/// 获取绑定账号的用量信息
#[tauri::command]
pub(crate) fn get_bound_usage(account_id: String) -> Result<UsageData, String> {
    if account_id.is_empty() {
        return Err("Missing account id".to_string());
    }

    let path = get_latest_bound_session_path(&account_id)?;
    let mut data = parse_rate_limits_from_file(&path)?;
    data.source_file = Some(path.to_string_lossy().to_string());
    Ok(data)
}

pub(crate) fn json_contains_string(value: &serde_json::Value, needle: &str) -> bool {
    match value {
        serde_json::Value::String(s) => s == needle,
        serde_json::Value::Array(items) => items.iter().any(|v| json_contains_string(v, needle)),
        serde_json::Value::Object(map) => map.values().any(|v| json_contains_string(v, needle)),
        _ => false,
    }
}

/// 从指定文件解析用量信息
#[tauri::command]
pub(crate) fn get_usage_from_file(file_path: String) -> Result<UsageData, String> {
    let path = PathBuf::from(file_path);
    if !path.exists() {
        return Err("Usage source file not found".to_string());
    }
    parse_rate_limits_from_file(&path)
}

/// 获取指定账号的用量信息
/// 需要先切换到该账号，然后查找其 session 文件
#[tauri::command]
pub(crate) fn get_account_usage(account_email: String) -> Result<UsageData, String> {
    let sessions_dir = get_codex_sessions_dir()?;

    if !sessions_dir.exists() {
        return Err("Sessions directory not found".to_string());
    }

    let mut all_files: Vec<PathBuf> = Vec::new();

    fn collect_jsonl_files(dir: &PathBuf, files: &mut Vec<PathBuf>) -> std::io::Result<()> {
        if dir.is_dir() {
            for entry in fs::read_dir(dir)? {
                let entry = entry?;
                let path = entry.path();
                if path.is_dir() {
                    collect_jsonl_files(&path, files)?;
                } else if path.extension().map_or(false, |ext| ext == "jsonl") {
                    files.push(path);
                }
            }
        }
        Ok(())
    }

    collect_jsonl_files(&sessions_dir, &mut all_files)
        .map_err(|e| format!("Failed to read sessions directory: {}", e))?;

    // 按修改时间排序（最新的在前）
    all_files.sort_by(|a, b| {
        let a_time = fs::metadata(a).and_then(|m| m.modified()).ok();
        let b_time = fs::metadata(b).and_then(|m| m.modified()).ok();
        b_time.cmp(&a_time)
    });

    // 遍历文件，查找包含指定账号的 rate_limits
    for file_path in all_files.iter().take(20) {
        // 只检查最近20个文件
        let file = match fs::File::open(file_path) {
            Ok(f) => f,
            Err(_) => continue,
        };

        let reader = BufReader::new(file);
        let mut found_account = false;
        let mut latest_rate_limits: Option<RateLimits> = None;

        for line in reader.lines() {
            let line = match line {
                Ok(l) => l,
                Err(_) => continue,
            };

            if line.is_empty() {
                continue;
            }

            let value: serde_json::Value = match serde_json::from_str(&line) {
                Ok(v) => v,
                Err(_) => continue,
            };

            // 仅在明确的上下文里匹配邮箱，避免误判
            if !found_account && !account_email.is_empty() {
                if let Some(entry_type) = value.get("type").and_then(|v| v.as_str()) {
                    if entry_type == "session_meta" || entry_type == "turn_context" {
                        if json_contains_string(&value, &account_email) {
                            found_account = true;
                        }
                    }
                }
            }

            // 解析 rate_limits
            if let Ok(event) = serde_json::from_value::<EventMsg>(value) {
                if event.msg_type == "event_msg" || event.msg_type == "token_count" {
                    if let Some(payload) = event.payload {
                        if let Some(rate_limits) = payload.get("rate_limits") {
                            if let Ok(rl) =
                                serde_json::from_value::<RateLimits>(rate_limits.clone())
                            {
                                latest_rate_limits = Some(rl);
                            }
                        }
                    }
                }
            }
        }

        // 如果找到了账号且有 rate_limits，返回结果
        if found_account {
            if let Some(rate_limits) = latest_rate_limits {
                if let (Some(primary), Some(secondary)) =
                    (rate_limits.primary, rate_limits.secondary)
                {
                    let primary_used = validate_used_percent(primary.used_percent)?;
                    let secondary_used = validate_used_percent(secondary.used_percent)?;
                    let five_hour_reset_ms = normalize_unix_timestamp_ms(primary.resets_at)?;
                    let weekly_reset_ms = normalize_unix_timestamp_ms(secondary.resets_at)?;
                    let last_updated = fs::metadata(file_path)
                        .and_then(|m| m.modified())
                        .ok()
                        .and_then(epoch_ms_from_system_time)
                        .map(|ms| ms.to_string())
                        .unwrap_or_else(now_epoch_ms_string);

                    return Ok(UsageData {
                        five_hour_percent_left: Some(100.0 - primary_used),
                        five_hour_reset_time_ms: Some(five_hour_reset_ms),
                        weekly_percent_left: Some(100.0 - secondary_used),
                        weekly_reset_time_ms: Some(weekly_reset_ms),
                        code_review_percent_left: None,
                        code_review_reset_time_ms: None,
                        last_updated,
                        source_file: Some(file_path.to_string_lossy().to_string()),
                    });
                }
            }
        }
    }

    Err(format!(
        "No usage data found for account: {}",
        account_email
    ))
}
