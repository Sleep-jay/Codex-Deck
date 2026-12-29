use crate::accounts::deserialize_subscription_instant;
use crate::clock::subscription_instant;
use crate::network_proxy;
use crate::profile::{fixture_root, get_codex_auth_path, read_account_auth};
use serde::{Deserialize, Serialize};
use std::fs;
use std::time::Duration;

#[derive(Debug, Deserialize)]
pub(crate) struct AuthTokens {
    pub(crate) id_token: Option<String>,
    pub(crate) access_token: Option<String>,
    pub(crate) refresh_token: Option<String>,
    pub(crate) account_id: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct AuthConfig {
    pub(crate) tokens: Option<AuthTokens>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct WhamAccountsCheckResponse {
    pub(crate) accounts: WhamAccounts,
}

/// The official Codex client accepts both current list and legacy keyed-map responses.
/// Only an exact selected-account match is usable; never fall back to the default account.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub(crate) enum WhamAccounts {
    List(Vec<WhamAccountEntry>),
    Map(std::collections::HashMap<String, WhamLegacyAccountEntry>),
}

#[derive(Debug, Deserialize)]
pub(crate) struct WhamLegacyAccountEntry {
    pub(crate) account: WhamAccountEntry,
    pub(crate) can_access_with_session: Option<bool>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct WhamAccountEntry {
    #[serde(default, deserialize_with = "deserialize_subscription_instant")]
    pub(crate) chatgpt_subscription_active_until: Option<String>,
    #[serde(alias = "account_id")]
    pub(crate) id: String,
    #[serde(default)]
    pub(crate) is_deactivated: bool,
    pub(crate) can_access_with_session: Option<bool>,
    pub(crate) account_user_id: Option<String>,
    pub(crate) structure: Option<String>,
    pub(crate) plan_type: Option<String>,
    pub(crate) name: Option<String>,
}

#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(crate) struct WhamAccountMetadata {
    pub(crate) billing: Option<BillingPeriod>,
    pub(crate) active_until_ms: Option<i64>,
    pub(crate) workspace_name: Option<String>,
    pub(crate) account_user_id: Option<String>,
    pub(crate) account_structure: Option<String>,
    pub(crate) plan_type: Option<String>,
}

pub(crate) fn take_non_empty_token(
    value: Option<String>,
    missing_message: &str,
) -> Result<String, String> {
    let value = value.unwrap_or_default();
    if value.trim().is_empty() {
        return Err(missing_message.to_string());
    }
    Ok(value)
}

pub(crate) fn is_current_chatgpt_account(chatgpt_account_id: &str) -> bool {
    get_current_auth_account_id()
        .map(|current_account_id| current_account_id == chatgpt_account_id)
        .unwrap_or(false)
}

pub(crate) fn extract_auth_credentials(auth_json: &str) -> Result<(String, String), String> {
    let auth: AuthConfig = serde_json::from_str(auth_json).map_err(|e| e.to_string())?;
    let tokens = auth
        .tokens
        .ok_or_else(|| "Missing tokens in auth.json".to_string())?;

    let access_token = take_non_empty_token(tokens.access_token, "Missing access token")?;
    let chatgpt_account_id = take_non_empty_token(tokens.account_id, "Missing ChatGPT account ID")?;

    Ok((access_token, chatgpt_account_id))
}

pub(crate) async fn fetch_wham_account_metadata(
    auth_json: &str,
    proxy_enabled: Option<bool>,
    proxy_url: Option<String>,
    proxy_mode: Option<String>,
) -> Result<Option<WhamAccountMetadata>, String> {
    if fixture_root()?.is_some() {
        return Err("隔离测试模式不发送账号网络请求。".into());
    }
    let (access_token, chatgpt_account_id) = extract_auth_credentials(auth_json)?;
    let client = network_proxy::client(
        proxy_mode,
        proxy_enabled,
        proxy_url,
        network_proxy::METADATA_URL,
    )
    .await?;

    let response = client
        .get(network_proxy::METADATA_URL)
        .header("Cache-Control", "no-cache")
        .header("Authorization", format!("Bearer {}", access_token))
        .header("Accept", "application/json")
        .header("ChatGPT-Account-Id", &chatgpt_account_id)
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !response.status().is_success() {
        return Err(format!(
            "wham/accounts/check 请求失败: {}",
            response.status()
        ));
    }

    let body = response.text().await.map_err(|e| e.to_string())?;
    let value: WhamAccountsCheckResponse =
        serde_json::from_str(&body).map_err(|e| e.to_string())?;
    Ok(select_wham_account_metadata(value, &chatgpt_account_id))
}

pub(crate) fn select_wham_account_metadata(
    value: WhamAccountsCheckResponse,
    account_id: &str,
) -> Option<WhamAccountMetadata> {
    if account_id.is_empty() || account_id == "default" {
        return None;
    }
    let account = match value.accounts {
        WhamAccounts::List(accounts) => {
            let mut matching = accounts
                .into_iter()
                .filter(|account| account.id == account_id);
            let account = matching.next()?;
            if matching.next().is_some() {
                return None;
            }
            account
        }
        WhamAccounts::Map(mut accounts) => {
            let entry = accounts.remove(account_id)?;
            if entry.account.id != account_id || entry.can_access_with_session == Some(false) {
                return None;
            }
            entry.account
        }
    };
    if account.is_deactivated || account.can_access_with_session == Some(false) {
        return None;
    }

    Some(WhamAccountMetadata {
        billing: None,
        active_until_ms: account
            .chatgpt_subscription_active_until
            .as_deref()
            .and_then(subscription_instant),
        workspace_name: match account.structure.as_deref() {
            Some("workspace") => account.name.filter(|name| !name.trim().is_empty()),
            _ => None,
        },
        account_user_id: account.account_user_id,
        account_structure: account.structure,
        plan_type: account
            .plan_type
            .and_then(|value| normalize_subscription_plan(&value)),
    })
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BillingPeriod {
    pub(crate) deadline_ms: i64,
    pub(crate) kind: String,
    pub(crate) expires_at_ms: Option<i64>,
}

pub(crate) fn select_billing_metadata(
    body: &serde_json::Value,
    id: &str,
) -> Option<WhamAccountMetadata> {
    if id.is_empty() || id == "default" {
        return None;
    }
    let entry = body.get("accounts")?.get(id)?;
    let account = entry.get("account")?;
    if account["account_id"].as_str()? != id
        || entry["can_access_with_session"] != true
        || account["is_deactivated"] == true
        || account["can_access_with_session"] == false
    {
        return None;
    }
    let plan = normalize_subscription_plan(account["plan_type"].as_str()?)?;
    let entitlement = &entry["entitlement"];
    let billing = if plan != "free" && entitlement["has_active_subscription"] == true {
        let time = |key: &str| {
            entitlement
                .get(key)?
                .as_str()
                .and_then(subscription_instant)
        };
        let expires_at_ms = time("expires_at");
        let cancel = time("cancels_at");
        let renew =
            time("renews_at").filter(|_| entry["last_active_subscription"]["will_renew"] != false);
        cancel
            .map(|t| (t, "cancel"))
            .or_else(|| renew.map(|t| (t, "renew")))
            .or_else(|| expires_at_ms.map(|t| (t, "expire")))
            .map(|(deadline_ms, kind)| BillingPeriod {
                deadline_ms,
                kind: kind.into(),
                expires_at_ms,
            })
    } else {
        None
    };
    Some(WhamAccountMetadata {
        active_until_ms: billing.as_ref().map(|b| b.deadline_ms),
        billing,
        plan_type: Some(plan),
        workspace_name: None,
        account_structure: None,
        account_user_id: None,
    })
}

pub(crate) async fn subscription_metadata(
    account_id: String,
    enabled: Option<bool>,
    url: Option<String>,
    mode: Option<String>,
) -> Result<Option<WhamAccountMetadata>, String> {
    let auth = read_account_auth(account_id)?;
    let (token, id) = extract_auth_credentials(&auth)?;
    let check = async {
        let client = network_proxy::client(
            mode.clone(),
            enabled,
            url.clone(),
            network_proxy::BILLING_URL,
        )
        .await
        .ok()?;
        let response = client
            .get(network_proxy::BILLING_URL)
            .bearer_auth(token)
            .header("ChatGPT-Account-Id", &id)
            .header("Cache-Control", "no-cache")
            .header("Accept", "application/json")
            .send()
            .await
            .ok()?
            .error_for_status()
            .ok()?;
        let body = response.json::<serde_json::Value>().await.ok()?;
        select_billing_metadata(&body, &id)
    };
    if let Ok(Some(details)) = tokio::time::timeout(Duration::from_secs(6), check).await {
        return Ok(Some(details));
    }
    // Some workspaces expose only the plan. Never infer a billing cycle from that SKU.
    tokio::time::timeout(
        Duration::from_secs(6),
        fetch_wham_account_metadata(&auth, enabled, url, mode),
    )
    .await
    .map_err(|_| "订阅同步超时".to_string())?
}

pub(crate) fn normalize_subscription_plan(value: &str) -> Option<String> {
    let plan = value.trim().to_ascii_lowercase();
    (!plan.is_empty()
        && plan != "unknown"
        && plan.len() <= 64
        && plan
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_'))
    .then_some(plan)
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionObservation {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) billing: Option<BillingPeriod>,
    #[serde(default)]
    pub(crate) billing_checked: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) active_until_ms: Option<i64>,
    pub(crate) status: String,
    pub(crate) plan_type: Option<String>,
    pub(crate) checked_at: String,
    pub(crate) last_confirmed_at: Option<String>,
}

impl SubscriptionObservation {
    pub(crate) fn from_metadata(
        metadata: Result<Option<WhamAccountMetadata>, String>,
        checked_at: String,
    ) -> Self {
        let billing = metadata
            .as_ref()
            .ok()
            .and_then(Option::as_ref)
            .and_then(|v| v.billing.clone());
        let active_until_ms = metadata
            .as_ref()
            .ok()
            .and_then(Option::as_ref)
            .filter(|v| v.plan_type.as_deref().is_some_and(|p| p != "free"))
            .and_then(|v| v.active_until_ms);
        let (status, plan_type) = match metadata {
            Ok(Some(value)) if value.plan_type.is_some() => ("confirmed", value.plan_type),
            Ok(_) => ("unknown", None),
            Err(_) => ("unavailable", None),
        };
        Self {
            status: status.into(),
            active_until_ms,
            billing,
            billing_checked: true,
            last_confirmed_at: plan_type.as_ref().map(|_| checked_at.clone()),
            plan_type,
            checked_at,
        }
    }
}

pub(crate) fn get_current_auth_account_id() -> Result<String, String> {
    let path = get_codex_auth_path()?;
    if !path.exists() {
        return Err("Codex auth.json not found".to_string());
    }
    let content = fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let auth: AuthConfig = serde_json::from_str(&content).map_err(|e| e.to_string())?;
    let tokens = auth
        .tokens
        .ok_or_else(|| "Missing tokens in auth.json".to_string())?;
    take_non_empty_token(tokens.account_id, "Missing account_id in auth.json")
}

#[tauri::command]
pub(crate) async fn get_wham_account_metadata(
    account_id: String,
    proxy_enabled: Option<bool>,
    proxy_url: Option<String>,
    proxy_mode: Option<String>,
) -> Result<Option<WhamAccountMetadata>, String> {
    if account_id.is_empty() {
        return Ok(None);
    }

    let auth_json = read_account_auth(account_id)?;
    tokio::time::timeout(
        Duration::from_secs(8),
        fetch_wham_account_metadata(&auth_json, proxy_enabled, proxy_url, proxy_mode),
    )
    .await
    .map_err(|_| "读取工作区信息超时。".to_string())?
}
