//! 前台、自动刷新和切换共用同一条短写入路径。不在锁内做网络请求或等待桌面重启。
use serde_json::Value;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::sync::Mutex;

static WRITE_LOCK: Mutex<()> = Mutex::new(());

pub(super) async fn write(
    op: impl FnOnce(&Path) -> Result<(), String> + Send + 'static,
) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || op(&crate::profile::get_accounts_store_path()?))
        .await
        .map_err(|_| "账号数据写入任务中断。".to_owned())?
}

fn transaction(
    path: &Path,
    edit: impl FnOnce(&mut Value) -> Result<bool, String>,
) -> Result<(), String> {
    let _guard = WRITE_LOCK.lock().map_err(|_| "账号数据暂时无法写入。")?;
    let original = match fs::read(path) {
        Ok(bytes) => Some(bytes),
        Err(e) if e.kind() == ErrorKind::NotFound => None,
        Err(e) => return Err(e.to_string()),
    };
    let mut store = match original.as_deref() {
        Some(bytes) => serde_json::from_slice(bytes).map_err(|e| e.to_string())?,
        None => Value::Null,
    };
    if edit(&mut store)? {
        let data = serde_json::to_vec_pretty(&store).map_err(|e| e.to_string())?;
        crate::persistence::atomic_write(path, &data, original.as_deref()).map_err(|e| {
            if e.kind() == ErrorKind::WouldBlock {
                "账号数据已被其他窗口更新，请重试。".to_owned()
            } else {
                e.to_string()
            }
        })?;
    }
    Ok(())
}

/// 用量由增量命令独立拥有。配置、别名和工作区的旧快照不能回滚其间完成的刷新。
pub(super) fn save(path: &Path, data: String) -> Result<(), String> {
    let mut incoming: Value = serde_json::from_str(&data).map_err(|e| e.to_string())?;
    transaction(path, |store| {
        let accounts = incoming["accounts"]
            .as_array_mut()
            .ok_or("账号列表格式无效。")?;
        if let Some(previous) = store["accounts"].as_array() {
            let stored: std::collections::HashMap<_, _> = previous
                .iter()
                .filter_map(|a| Some((a["id"].as_str()?, a)))
                .collect();
            // 删除当前账号时允许现有移除流程选后继，否则以独立切换的结果为准。
            let removed_active = previous
                .iter()
                .find(|a| a["isActive"] == true)
                .is_some_and(|a| !accounts.iter().any(|current| current["id"] == a["id"]));
            for account in accounts {
                if let Some(saved) = account["id"].as_str().and_then(|id| stored.get(id)) {
                    if saved["usageInfo"].is_object() {
                        account["usageInfo"] = saved["usageInfo"].clone();
                    }
                    let previous_info = &saved["accountInfo"];
                    let incoming_info = &account["accountInfo"];
                    if previous_info["accountId"] == incoming_info["accountId"]
                        && previous_info["userId"] == incoming_info["userId"]
                        && previous_info["subscriptionRecordedAt"]
                            .as_u64()
                            .is_some_and(|old| {
                                incoming_info["subscriptionRecordedAt"]
                                    .as_u64()
                                    .is_none_or(|new| old >= new)
                            })
                    {
                        if let Some(info) = account["accountInfo"].as_object_mut() {
                            for field in [
                                "subscriptionActiveUntil",
                                "subscriptionRecordedAt",
                                "subscriptionReferencePlanType",
                            ] {
                                if let Some(value) = previous_info.get(field) {
                                    info.insert(field.into(), value.clone());
                                } else {
                                    info.remove(field);
                                }
                            }
                        }
                    }
                    if !removed_active && saved["isActive"].is_boolean() {
                        account["isActive"] = saved["isActive"].clone();
                    }
                }
            }
        }
        if *store == incoming {
            return Ok(false);
        }
        *store = incoming;
        Ok(true)
    })
}

pub(super) fn set_active(path: &Path, account_id: Option<&str>) -> Result<(), String> {
    transaction(path, |store| {
        if store.is_null() && account_id.is_none() {
            return Ok(false);
        }
        let accounts = store["accounts"].as_array_mut().ok_or("找不到账号列表。")?;
        if let Some(id) = account_id {
            if id.is_empty() || !accounts.iter().any(|a| a["id"].as_str() == Some(id)) {
                return Err("目标账号已不存在。".into());
            }
        }
        let mut changed = false;
        for account in accounts {
            let active = account_id.is_some() && account["id"].as_str() == account_id;
            if account["isActive"] != active {
                account["isActive"] = Value::Bool(active);
                changed = true;
            }
        }
        Ok(changed)
    })
}

/// Synchronize only the login reference, without allowing a full snapshot to undo a
/// concurrent removal, plan observation or active-session change.
pub(super) fn update_login_reference(
    path: &Path,
    account_id: &str,
    workspace_id: &str,
    user_id: &str,
    recorded_at: u64,
    reference_plan_type: Option<String>,
    active_until: Option<Value>,
) -> Result<(), String> {
    if user_id.is_empty()
        || workspace_id.is_empty()
        || !(946_684_800_000..4_102_444_800_000).contains(&recorded_at)
        || recorded_at > crate::clock::now_epoch_ms_u64().saturating_add(60_000)
    {
        return Ok(());
    }
    transaction(path, |store| {
        let Some(account) = store["accounts"].as_array_mut().and_then(|accounts| {
            accounts.iter_mut().find(|a| {
                a["id"].as_str() == Some(account_id)
                    && a["accountInfo"]["accountId"].as_str() == Some(workspace_id)
                    && a["accountInfo"]["userId"].as_str() == Some(user_id)
            })
        }) else {
            return Ok(false);
        };
        let Some(info) = account["accountInfo"].as_object_mut() else {
            return Ok(false);
        };
        if info
            .get("subscriptionRecordedAt")
            .and_then(Value::as_u64)
            .is_some_and(|old| old >= recorded_at)
        {
            return Ok(false);
        }
        info.insert("subscriptionRecordedAt".into(), recorded_at.into());
        if let Some(plan) =
            reference_plan_type.and_then(|p| crate::billing::normalize_subscription_plan(&p))
        {
            info.insert("subscriptionReferencePlanType".into(), plan.into());
        } else {
            info.remove("subscriptionReferencePlanType");
        }
        if let Some(value) = active_until.filter(|v| v.is_string() || v.as_u64().is_some()) {
            info.insert("subscriptionActiveUntil".into(), value);
        } else {
            // A newer login with no deadline must not perpetuate the older billing snapshot.
            info.remove("subscriptionActiveUntil");
        }
        Ok(true)
    })
}

fn timestamp_ms(usage: &Value) -> Option<i64> {
    let value = usage["lastUpdated"].as_str()?;
    value.parse::<i64>().ok().or_else(|| {
        chrono::DateTime::parse_from_rfc3339(value)
            .ok()
            .map(|t| t.timestamp_millis())
    })
}

pub(super) fn update_usage(
    path: &Path,
    account_id: &str,
    mut usage: Value,
    background_started: Option<i64>,
) -> Result<(), String> {
    if account_id.is_empty() || !usage.is_object() {
        return Err("账号或用量数据无效。".into());
    }
    transaction(path, |store| {
        let account = store["accounts"].as_array_mut().and_then(|accounts| {
            accounts
                .iter_mut()
                .find(|a| a["id"].as_str() == Some(account_id))
        });
        // 请求期间账号可能被移除。迟到的响应不能重新创建已删除的账号。
        let Some(account) = account else {
            return Ok(false);
        };
        let old = &account["usageInfo"];
        if let Some(last) = timestamp_ms(old) {
            if background_started.is_some_and(|started| last > started)
                || timestamp_ms(&usage).is_some_and(|current| last > current)
            {
                return Ok(false);
            }
        }
        // Subscription observations are independent of quota success. Preserve the last confirmed
        // plan on failures, explicitly marked stale; a new valid plan replaces it, even Free.
        let previous = &old["subscription"];
        let mut observation = usage["subscription"].clone();
        let observation_time = |value: &Value| {
            value["checkedAt"]
                .as_str()
                .and_then(|s| s.parse::<i64>().ok())
        };
        if !observation.is_object() {
            // Older callers or a whole-request failure cannot masquerade as a fresh subscription.
            if previous.is_object() {
                observation = previous.clone();
                observation["status"] = "unavailable".into();
            }
        } else if observation_time(previous)
            .zip(observation_time(&observation))
            .is_some_and(|(old, new)| old > new)
        {
            observation = previous.clone();
        } else if observation["status"] != "confirmed" {
            observation["planType"] = previous["planType"].clone();
            observation["lastConfirmedAt"] = previous["lastConfirmedAt"].clone();
        }
        // A transient billing failure may still yield a valid SKU from the plan-only API.
        if previous["billing"].is_object()
            && !observation["billing"].is_object()
            && observation["planType"] == previous["planType"]
            && observation["planType"] != "free"
        {
            observation["billing"] = previous["billing"].clone();
            observation["activeUntilMs"] = previous["activeUntilMs"].clone();
            observation["billingCached"] = true.into();
        }
        if usage["status"] == "error" {
            // 不把失败时间伪装成成功刷新时间，错误标记和最后一次有效数据并存。
            let message = usage.get("message").cloned().unwrap_or(Value::Null);
            usage = old
                .as_object()
                .cloned()
                .map(Value::Object)
                .unwrap_or_default();
            usage["status"] = "error".into();
            usage["message"] = message;
        }
        if observation.is_object() {
            usage["subscription"] = observation;
        }
        if *old == usage {
            return Ok(false);
        }
        account["usageInfo"] = usage;
        Ok(true)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let dir = std::env::temp_dir().join(format!(
                "codex-store-{}-{}-{}",
                std::process::id(),
                crate::clock::now_epoch_ms_u64(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&dir).unwrap();
            let path = dir.join("fake-accounts.json");
            save(&path, json!({
                "config":{"theme":"light","futureSetting":4},
                "accounts":[
                    {"id":"alpha","isActive":true,"accountInfo":{"extra":"keep"},"usageInfo":{
                        "status":"ok","lastUpdated":"1000","fiveHourLimit":{"percentLeft":47,"resetTime":"07-04 08:03"}
                    }},
                    {"id":"beta","isActive":false}
                ]}).to_string()).unwrap();
            Self(path)
        }
        fn read(&self) -> Value {
            serde_json::from_slice(&fs::read(&self.0).unwrap()).unwrap()
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
            let _ = fs::remove_dir(self.0.parent().unwrap());
        }
    }

    #[test]
    fn plan_observation_refresh_is_independent_of_quota_and_preserves_failed_or_older_cache() {
        let f = Fixture::new();
        update_usage(&f.0, "alpha", json!({"status":"ok","lastUpdated":"2000",
            "fiveHourLimit":{"percentLeft":47},
            "subscription":{"status":"confirmed","checkedAt":"2000","planType":"plus","lastConfirmedAt":"2000"}}), None).unwrap();
        // Plan downgrades are recorded even when the quota endpoint fails.
        update_usage(&f.0, "alpha", json!({"status":"error",
            "subscription":{"status":"confirmed","checkedAt":"3000","planType":"free","lastConfirmedAt":"3000"}}), None).unwrap();
        let result = f.read();
        let usage = &result["accounts"][0]["usageInfo"];
        assert_eq!(usage["lastUpdated"], "2000");
        assert_eq!(usage["fiveHourLimit"]["percentLeft"], 47);
        assert_eq!(usage["subscription"]["planType"], "free");
        assert_eq!(usage["subscription"]["status"], "confirmed");

        // Missing plan and offline responses preserve the history, not current-plan truth.
        update_usage(
            &f.0,
            "alpha",
            json!({"status":"no_usage",
            "subscription":{"status":"unknown","checkedAt":"4000"}}),
            None,
        )
        .unwrap();
        update_usage(
            &f.0,
            "alpha",
            json!({"status":"error",
            "subscription":{"status":"unavailable","checkedAt":"5000"}}),
            None,
        )
        .unwrap();
        let result = f.read();
        let plan = &result["accounts"][0]["usageInfo"]["subscription"];
        assert_eq!(plan["status"], "unavailable");
        assert_eq!(plan["planType"], "free");
        assert_eq!(plan["lastConfirmedAt"], "3000");

        // A delayed paid-plan response from before the downgrade cannot revert the cache.
        update_usage(&f.0, "alpha", json!({"status":"ok",
            "subscription":{"status":"confirmed","checkedAt":"2500","planType":"plus","lastConfirmedAt":"2500"}}), None).unwrap();
        assert_eq!(&f.read()["accounts"][0]["usageInfo"]["subscription"], plan);

        // A renewed plan can later reappear from a genuinely newer official observation.
        update_usage(&f.0, "alpha", json!({"status":"ok",
            "subscription":{"status":"confirmed","checkedAt":"6000","planType":"plus","lastConfirmedAt":"6000"}}), None).unwrap();
        assert_eq!(
            f.read()["accounts"][0]["usageInfo"]["subscription"]["planType"],
            "plus"
        );
    }

    #[test]
    fn newer_matching_login_snapshot_updates_reference_and_never_reverts() {
        let f = Fixture::new();
        let mut initial = f.read();
        let t = crate::clock::now_epoch_ms_u64() - 4000;
        initial["accounts"][0]["accountInfo"] = json!({"accountId":"ws","userId":"u",
            "subscriptionActiveUntil": "2026-12-29T01:00:00Z", "subscriptionRecordedAt": t});
        save(&f.0, initial.to_string()).unwrap();
        let stale = f.read();
        // Wrong identity and stale login cannot change the reference.
        update_login_reference(
            &f.0,
            "alpha",
            "ws",
            "other",
            t + 1000,
            Some("plus".into()),
            Some(json!("2027-01-29T01:00:00Z")),
        )
        .unwrap();
        update_login_reference(
            &f.0,
            "alpha",
            "ws",
            "u",
            t - 1,
            Some("plus".into()),
            Some(json!("2027-01-29T01:00:00Z")),
        )
        .unwrap();
        assert_eq!(f.read(), stale);
        // Normal refreshed identity snapshot carries a new billing-period reference.
        update_login_reference(
            &f.0,
            "alpha",
            "ws",
            "u",
            t + 1000,
            Some("plus".into()),
            Some(json!("2027-01-29T01:00:00Z")),
        )
        .unwrap();
        save(&f.0, stale.to_string()).unwrap();
        let observed = f.read();
        assert_eq!(
            observed["accounts"][0]["accountInfo"]["subscriptionActiveUntil"],
            "2027-01-29T01:00:00Z"
        );
        assert_eq!(
            observed["accounts"][0]["accountInfo"]["subscriptionRecordedAt"],
            t + 1000
        );
        assert_eq!(
            observed["accounts"][0]["accountInfo"]["subscriptionReferencePlanType"],
            "plus"
        );
        // Newer credentials without a date explicitly clear the historical snapshot.
        update_login_reference(
            &f.0,
            "alpha",
            "ws",
            "u",
            t + 2000,
            Some("plus".into()),
            None,
        )
        .unwrap();
        assert!(f.read()["accounts"][0]["accountInfo"]
            .get("subscriptionActiveUntil")
            .is_none());
    }

    #[test]
    fn two_quota_updates_and_switch_can_finish_in_any_order() {
        let f = Fixture::new();
        let path = &f.0;
        std::thread::scope(|s| {
            s.spawn(|| {
                update_usage(
                    path,
                    "alpha",
                    json!({"status":"ok","lastUpdated":"2000"}),
                    None,
                )
                .unwrap()
            });
            s.spawn(|| {
                update_usage(
                    path,
                    "beta",
                    json!({"status":"ok","lastUpdated":"3000"}),
                    None,
                )
                .unwrap()
            });
            s.spawn(|| set_active(path, Some("beta")).unwrap());
        });
        let data = f.read();
        let a = &data["accounts"];
        assert_eq!(a[0]["usageInfo"]["lastUpdated"], "2000");
        assert!(a[0]["usageInfo"].get("fiveHourLimit").is_none());
        assert_eq!(a[1]["usageInfo"]["lastUpdated"], "3000");
        assert_eq!(a[0]["isActive"], false);
        assert_eq!(a[1]["isActive"], true);
        assert_eq!(a[0]["accountInfo"]["extra"], "keep");
        assert_eq!(data["config"]["futureSetting"], 4);
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
    }

    #[test]
    fn stale_full_save_cannot_undo_usage_or_switch() {
        let f = Fixture::new();
        let mut snapshot = f.read();
        set_active(&f.0, Some("beta")).unwrap();
        update_usage(
            &f.0,
            "beta",
            json!({"status":"ok","lastUpdated":"2000"}),
            None,
        )
        .unwrap();
        snapshot["config"]["theme"] = "dark".into();
        save(&f.0, snapshot.to_string()).unwrap();
        let stored = f.read();
        assert_eq!(stored["config"]["theme"], "dark");
        assert_eq!(stored["accounts"][1]["isActive"], true);
        assert_eq!(stored["accounts"][0]["isActive"], false);
        assert_eq!(stored["accounts"][1]["usageInfo"]["lastUpdated"], "2000");
        set_active(&f.0, None).unwrap();
        assert!(f.read()["accounts"]
            .as_array()
            .unwrap()
            .iter()
            .all(|a| a["isActive"] == false));
    }

    #[test]
    fn failed_refresh_preserves_last_good_metrics_but_reauth_does_not_masquerade_as_success() {
        let f = Fixture::new();
        update_usage(
            &f.0,
            "alpha",
            json!({"status":"error","message":"timeout","lastUpdated":"9000"}),
            None,
        )
        .unwrap();
        let a = &f.read()["accounts"][0]["usageInfo"];
        assert_eq!(a["lastUpdated"], "1000");
        assert_eq!(a["fiveHourLimit"]["percentLeft"], 47);
        assert_eq!(a["status"], "error");
        assert_eq!(a["message"], "timeout");
        update_usage(
            &f.0,
            "beta",
            json!({"status":"error","message":"offline","lastUpdated":"9000"}),
            None,
        )
        .unwrap();
        assert!(f.read()["accounts"][1]["usageInfo"]
            .get("lastUpdated")
            .is_none());
        update_usage(&f.0, "alpha", json!({"status":"expired"}), None).unwrap();
        assert!(f.read()["accounts"][0]["usageInfo"]
            .get("fiveHourLimit")
            .is_none());
    }

    #[test]
    fn delayed_result_or_deleted_target_does_not_revert_state() {
        let f = Fixture::new();
        let old = f.read();
        update_usage(
            &f.0,
            "alpha",
            json!({"status":"ok","lastUpdated":"999"}),
            None,
        )
        .unwrap();
        update_usage(
            &f.0,
            "alpha",
            json!({"status":"error","lastUpdated":"5000"}),
            Some(999),
        )
        .unwrap();
        update_usage(
            &f.0,
            "deleted",
            json!({"status":"ok","lastUpdated":"5000"}),
            None,
        )
        .unwrap();
        assert!(set_active(&f.0, Some("deleted")).is_err());
        assert_eq!(f.read(), old);
        assert_eq!(
            timestamp_ms(&json!({"lastUpdated":"1970-01-01T00:00:01Z"})),
            Some(1000)
        );
    }

    #[test]
    fn removal_of_active_account_keeps_valid_successor() {
        let f = Fixture::new();
        let mut snapshot = f.read();
        snapshot["accounts"].as_array_mut().unwrap().remove(0);
        snapshot["accounts"][0]["isActive"] = true.into();
        save(&f.0, snapshot.to_string()).unwrap();
        assert_eq!(f.read()["accounts"][0]["isActive"], true);
        update_usage(&f.0, "alpha", json!({"status":"ok"}), None).unwrap();
        assert_eq!(f.read()["accounts"].as_array().unwrap().len(), 1);
    }
}
