use crate::account_store;
use crate::billing::SubscriptionObservation;
use crate::desktop;
use crate::profile::get_accounts_store_path;
use crate::quotas::UsageResult;
use chrono::{Local, TimeZone};
use serde::{Deserialize, Serialize};
use std::fs;

#[derive(Debug, Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(crate) struct QuotaWindow {
    pub(crate) percent_left: f64,
    pub(crate) reset_time: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) reset_at_ms: Option<i64>,
}

#[derive(Debug, Deserialize, Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ContextWindow {
    pub(crate) percent_left: f64,
    pub(crate) used: String,
    pub(crate) total: String,
}

#[derive(Debug, Deserialize, Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UsageSnapshot {
    pub(crate) status: Option<String>,
    pub(crate) message: Option<String>,
    pub(crate) plan_type: Option<String>,
    pub(crate) context_window: Option<ContextWindow>,
    pub(crate) five_hour_limit: Option<QuotaWindow>,
    pub(crate) weekly_limit: Option<QuotaWindow>,
    pub(crate) code_review_limit: Option<QuotaWindow>,
    pub(crate) last_updated: Option<String>,
    pub(crate) source_file: Option<String>,
    pub(crate) subscription: Option<SubscriptionObservation>,
}

#[derive(Debug, Deserialize, Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Organization {
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) role: String,
    pub(crate) is_default: Option<bool>,
}

#[derive(Debug, Deserialize, Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AccountProfile {
    pub(crate) email: String,
    pub(crate) plan_type: String,
    pub(crate) account_id: Option<String>,
    pub(crate) user_id: Option<String>,
    pub(crate) account_user_id: Option<String>,
    pub(crate) account_structure: Option<String>,
    pub(crate) workspace_name: Option<String>,
    #[serde(default, deserialize_with = "deserialize_subscription_instant")]
    pub(crate) subscription_active_until: Option<String>,
    pub(crate) subscription_reference_plan_type: Option<String>,
    pub(crate) subscription_recorded_at: Option<u64>,
    pub(crate) organizations: Option<Vec<Organization>>,
}

pub(crate) fn deserialize_subscription_instant<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<String>, D::Error> {
    Ok(
        match Option::<serde_json::Value>::deserialize(deserializer)? {
            Some(serde_json::Value::String(value)) => Some(value),
            Some(serde_json::Value::Number(value)) if value.is_u64() => Some(value.to_string()),
            _ => None,
        },
    )
}

#[derive(Debug, Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AccountSnapshot {
    pub(crate) id: String,
    pub(crate) alias: String,
    pub(crate) account_info: AccountProfile,
    pub(crate) usage_info: Option<UsageSnapshot>,
    pub(crate) is_active: bool,
    pub(crate) created_at: String,
    pub(crate) updated_at: String,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Preferences {
    pub(crate) auto_refresh_interval: Option<u64>,
    pub(crate) codex_path: Option<String>,
    pub(crate) close_behavior: Option<String>,
    pub(crate) theme: Option<String>,
    pub(crate) language: Option<String>,
    pub(crate) has_initialized: Option<bool>,
    pub(crate) proxy_enabled: Option<bool>,
    pub(crate) proxy_url: Option<String>,
    pub(crate) proxy_mode: Option<String>,
    pub(crate) auto_restart_codex_on_switch: Option<bool>,
    pub(crate) skip_switch_restart_confirm: Option<bool>,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DeckSnapshot {
    pub(crate) version: String,
    pub(crate) accounts: Vec<AccountSnapshot>,
    pub(crate) config: Preferences,
}

/// 加载账号存储数据
#[tauri::command]
pub(crate) async fn load_accounts_store() -> Result<String, String> {
    let path = get_accounts_store_path()?;

    if !path.exists() {
        return Err("Store file not found".to_string());
    }

    fs::read_to_string(&path).map_err(|e| e.to_string())
}

/// 保存账号存储数据
#[tauri::command]
pub(crate) async fn save_accounts_store(data: String) -> Result<(), String> {
    account_store::write(move |path| account_store::save(path, data)).await
}

#[tauri::command]
pub(crate) async fn update_account_usage(
    account_id: String,
    usage_info: serde_json::Value,
) -> Result<(), String> {
    account_store::write(move |path| {
        account_store::update_usage(path, &account_id, usage_info, None)
    })
    .await
}

#[tauri::command]
pub(crate) async fn update_login_reference(
    account_id: String,
    workspace_id: String,
    user_id: String,
    recorded_at: u64,
    reference_plan_type: Option<String>,
    active_until: Option<serde_json::Value>,
) -> Result<(), String> {
    account_store::write(move |path| {
        account_store::update_login_reference(
            path,
            &account_id,
            &workspace_id,
            &user_id,
            recorded_at,
            reference_plan_type,
            active_until,
        )
    })
    .await
}

#[tauri::command]
pub(crate) async fn set_active_account(account_id: Option<String>) -> Result<(), String> {
    account_store::write(move |path| account_store::set_active(path, account_id.as_deref())).await
}

pub(crate) fn load_accounts_store_data() -> Result<DeckSnapshot, String> {
    let path = get_accounts_store_path()?;

    if !path.exists() {
        return Ok(DeckSnapshot {
            version: "1.0.0".to_string(),
            accounts: Vec::new(),
            config: Preferences {
                auto_refresh_interval: Some(30),
                codex_path: Some("codex".to_string()),
                close_behavior: Some("ask".to_string()),
                theme: Some("system".to_string()),
                language: None,
                has_initialized: Some(false),
                proxy_mode: Some("system".into()),
                proxy_enabled: Some(false),
                proxy_url: Some("http://127.0.0.1:7890".to_string()),
                auto_restart_codex_on_switch: Some(false),
                skip_switch_restart_confirm: Some(false),
            },
        });
    }

    let content = fs::read_to_string(&path).map_err(|e| e.to_string())?;
    serde_json::from_str(&content).map_err(|e| e.to_string())
}

pub(crate) fn format_usage_reset_time(reset_time_ms: i64) -> Result<String, String> {
    if reset_time_ms <= 0 {
        return Err("Invalid reset timestamp".to_string());
    }

    let date_time = Local
        .timestamp_millis_opt(reset_time_ms)
        .single()
        .ok_or_else(|| "Invalid reset timestamp".to_string())?;

    Ok(date_time.format("%m-%d %H:%M").to_string())
}

pub(crate) fn snapshot_from_usage(result: &UsageResult) -> UsageSnapshot {
    let mut summary = UsageSnapshot {
        status: Some(result.status.clone()),
        message: result.message.clone(),
        plan_type: result.plan_type.clone(),
        subscription: result.subscription.clone(),
        context_window: None,
        five_hour_limit: None,
        weekly_limit: None,
        code_review_limit: None,
        last_updated: None,
        source_file: result
            .usage
            .as_ref()
            .and_then(|usage| usage.source_file.clone()),
    };

    if let Some(usage) = &result.usage {
        summary.last_updated = Some(usage.last_updated.clone());

        let limit = |percent: Option<f64>, reset: Option<i64>| {
            let percent_left = percent?.round().clamp(0.0, 100.0);
            let reset_at_ms = reset.filter(|ms| (946_684_800_000..4_102_444_800_000).contains(ms));
            let reset_time = reset_at_ms
                .and_then(|ms| format_usage_reset_time(ms).ok())
                .unwrap_or_default();
            Some(QuotaWindow {
                percent_left,
                reset_time,
                reset_at_ms,
            })
        };
        summary.five_hour_limit =
            limit(usage.five_hour_percent_left, usage.five_hour_reset_time_ms);
        summary.weekly_limit = limit(usage.weekly_percent_left, usage.weekly_reset_time_ms);
        summary.code_review_limit = limit(
            usage.code_review_percent_left,
            usage.code_review_reset_time_ms,
        );
    }

    summary
}

#[tauri::command]
pub(crate) async fn switch_codex_account(
    account_id: String,
    restart_desktop: bool,
) -> Result<desktop::SwitchResult, String> {
    tauri::async_runtime::spawn_blocking(move || desktop::switch(&account_id, restart_desktop))
        .await
        .map_err(|_| "切换任务意外中断，请检查当前账号状态。".to_string())?
}
