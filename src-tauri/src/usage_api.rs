use crate::billing::{is_current_chatgpt_account, take_non_empty_token, AuthConfig};
use crate::clock::now_epoch_ms_string;
use crate::network_proxy;
use crate::profile::{fixture_root, read_account_auth};
use crate::quotas::{parse_optional_rate_limit, parse_rate_limits, UsageData, UsageResult};
use crate::usage_refresh;

/// 通过 wham/usage API 获取 Codex quota
#[tauri::command]
pub(crate) async fn get_codex_wham_usage(
    account_id: String,
    proxy_enabled: Option<bool>,
    proxy_url: Option<String>,
    proxy_mode: Option<String>,
) -> Result<UsageResult, String> {
    usage_refresh::request(account_id, proxy_enabled, proxy_url, proxy_mode).await
}

pub(crate) async fn fetch_codex_wham_usage(
    account_id: String,
    proxy_enabled: Option<bool>,
    proxy_url: Option<String>,
    proxy_mode: Option<String>,
) -> Result<UsageResult, String> {
    if fixture_root()?.is_some() {
        return Err("隔离测试模式不发送账号网络请求。".into());
    }
    if account_id.is_empty() {
        return Ok(problem("missing_account_id", "缺少 ChatGPT account ID"));
    }
    let auth: AuthConfig =
        serde_json::from_str(&read_account_auth(account_id)?).map_err(|e| e.to_string())?;
    let Some(tokens) = auth.tokens else {
        return Ok(problem("missing_token", "缺少 access token"));
    };
    let Ok(token) = take_non_empty_token(tokens.access_token, "Missing access token") else {
        return Ok(problem("missing_token", "缺少 access token"));
    };
    let Ok(workspace) = take_non_empty_token(tokens.account_id, "Missing workspace") else {
        return Ok(problem("missing_account_id", "缺少 ChatGPT account ID"));
    };
    let client = match network_proxy::client(
        proxy_mode,
        proxy_enabled,
        proxy_url,
        network_proxy::USAGE_URL,
    )
    .await
    {
        Ok(client) => client,
        Err(message) => return Ok(problem("error", message)),
    };
    let request = || {
        client
            .get(network_proxy::USAGE_URL)
            .bearer_auth(&token)
            .header("Accept", "application/json")
            .header("ChatGPT-Account-Id", &workspace)
            .send()
    };

    let response = match request().await {
        Ok(value) => value,
        Err(_) => {
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            match request().await {
                Ok(value) => value,
                Err(e) => return Ok(problem("error", format!("请求失败（已重试）: {e}"))),
            }
        }
    };
    if !response.status().is_success() {
        let status = response.status();
        let current =
            status == reqwest::StatusCode::UNAUTHORIZED && is_current_chatgpt_account(&workspace);
        return Ok(http_problem(status, current));
    }
    let body = response.text().await.map_err(|e| e.to_string())?;
    let value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    Ok(decode_usage(&value, now_epoch_ms_string()))
}

fn problem(status: &str, message: impl Into<String>) -> UsageResult {
    UsageResult {
        status: status.into(),
        message: Some(message.into()),
        subscription: None,
        usage: None,
        plan_type: None,
    }
}

fn http_problem(status: reqwest::StatusCode, current: bool) -> UsageResult {
    match status.as_u16() {
        401 if current => problem("expired", "当前账号登录已失效，请重新登录 Codex"),
        401 => problem("stale_token", "登录记录已失效，请重新登录此账号"),
        403 => problem("forbidden", "当前账号访问受限"),
        _ => problem("error", format!("用量请求失败: {status}")),
    }
}

// The decoder is independent of the network and the machine clock.
fn decode_usage(value: &serde_json::Value, observed: String) -> UsageResult {
    let plan_type = value
        .get("plan_type")
        .and_then(|p| p.as_str())
        .map(str::to_owned);
    let limits = value
        .get("rate_limit")
        .or_else(|| value.get("rate_limits"))
        .ok_or_else(|| "Missing rate_limit in response".to_string())
        .and_then(parse_rate_limits);
    let parsed_limits = match limits {
        Ok(limits) => limits,
        Err(reason) => {
            return UsageResult {
                plan_type,
                ..problem("no_usage", reason)
            }
        }
    };
    let code_review = value
        .get("code_review_rate_limit")
        .and_then(parse_optional_rate_limit);

    let usage = UsageData {
        five_hour_percent_left: parsed_limits
            .five_hour
            .as_ref()
            .map(|limit| limit.percent_left),
        five_hour_reset_time_ms: parsed_limits
            .five_hour
            .as_ref()
            .map(|limit| limit.reset_time_ms),
        weekly_percent_left: parsed_limits
            .weekly
            .as_ref()
            .map(|limit| limit.percent_left),
        weekly_reset_time_ms: parsed_limits
            .weekly
            .as_ref()
            .map(|limit| limit.reset_time_ms),
        code_review_percent_left: code_review.as_ref().map(|l| l.percent_left),
        code_review_reset_time_ms: code_review.as_ref().map(|l| l.reset_time_ms),
        last_updated: observed,
        source_file: None,
    };

    UsageResult {
        status: "ok".to_string(),
        message: None,
        plan_type,
        usage: Some(usage),
        subscription: None,
    }
}

#[test]
fn distinguishes_expired_and_inactive_logins() {
    use reqwest::StatusCode;
    assert_eq!(
        http_problem(StatusCode::UNAUTHORIZED, true).status,
        "expired"
    );
    assert_eq!(
        http_problem(StatusCode::UNAUTHORIZED, false).status,
        "stale_token"
    );
    assert_eq!(
        http_problem(StatusCode::FORBIDDEN, false).status,
        "forbidden"
    );
}

#[test]
fn missing_quota_preserves_plan_without_inventing_limits() {
    let result = decode_usage(&serde_json::json!({"plan_type":"plus"}), "42".into());
    assert_eq!(result.status, "no_usage");
    assert!(result.usage.is_none());
    assert_eq!(result.plan_type.as_deref(), Some("plus"));
}
