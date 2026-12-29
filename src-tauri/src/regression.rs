use crate::accounts::{
    format_usage_reset_time, snapshot_from_usage, AccountProfile, AccountSnapshot, QuotaWindow,
    UsageSnapshot,
};
use crate::billing::{
    select_billing_metadata, select_wham_account_metadata, SubscriptionObservation,
    WhamAccountsCheckResponse,
};
use crate::clock::subscription_instant;
use crate::language::{app_title, resolve_locale, tray_catalog};
use crate::login::{
    auth_snapshot_changed, normalize_codex_command_input, normalize_login_timeout_seconds,
    resolve_login_invocation, validate_login_auth_json, AuthSnapshot, LoginCommandMode,
    DEFAULT_LOGIN_TIMEOUT_SECONDS,
};
use crate::quotas::{parse_rate_limits, UsageData, UsageResult};
use crate::scheduler::{account_due, should_run_background_auto_refresh};
use crate::window::{
    build_tray_account_detail, build_tray_account_title, normalize_tray_close_behavior,
};

#[cfg(test)]
mod subscription_metadata_tests {
    use super::*;
    use serde_json::json;

    fn observation(value: serde_json::Value, id: &str) -> SubscriptionObservation {
        let response = serde_json::from_value::<WhamAccountsCheckResponse>(value)
            .map(|r| select_wham_account_metadata(r, id))
            .map_err(|_| "schema".into());
        SubscriptionObservation::from_metadata(response, "1798500000000".into())
    }

    #[test]
    fn official_plan_replaces_old_token_claim_independently_of_billing_cycle() {
        let paid = observation(
            json!({"accounts":[{"id":"target","plan_type":"plus"},
            {"id":"other","plan_type":"pro"}]}),
            "target",
        );
        assert_eq!(paid.status, "confirmed");
        assert_eq!(paid.plan_type.as_deref(), Some("plus"));
        assert_eq!(paid.last_confirmed_at.as_deref(), Some("1798500000000"));
        // A downgraded account must become Free even if a stored login claim once said Plus.
        let free = observation(
            json!({"accounts":{"target":{"account":{"account_id":"target","plan_type":"free"}},
            "default":{"account":{"account_id":"other","plan_type":"pro"}}}}),
            "target",
        );
        assert_eq!(free.status, "confirmed");
        assert_eq!(free.plan_type.as_deref(), Some("free"));
        // Accounts contract does not define actual cancellation, billing date or renewal flags.
        // Do not derive them from unsupported fields, quota, or an absent next-renewal date.
        let paid_until_period_ends = observation(
            json!({"accounts":[{"id":"target","plan_type":"plus",
            "cancel_at_period_end":true,"next_renewal_at":null}]}),
            "target",
        );
        assert_eq!(paid_until_period_ends.plan_type.as_deref(), Some("plus"));
        let encoded = serde_json::to_value(paid_until_period_ends).unwrap();
        assert!(encoded.get("subscriptionActiveUntil").is_none());
        assert!(encoded.get("autoRenew").is_none());
    }

    #[test]
    fn billing_uses_new_cycle_without_switching_and_distinguishes_service_expiry() {
        let mut body = json!({"accounts":{"target":{
            "account":{"account_id":"target","plan_type":"plus"},
            "can_access_with_session":true,
            "entitlement":{"has_active_subscription":true,"renews_at":"2027-01-29T01:21:47Z",
                "expires_at":"2027-01-29T07:21:47Z"}
        }}});
        let billing = select_billing_metadata(&body, "target")
            .unwrap()
            .billing
            .unwrap();
        assert_eq!(billing.kind, "renew");
        assert_eq!(
            billing.expires_at_ms.unwrap() - billing.deadline_ms,
            6 * 3600_000
        );
        assert!(select_billing_metadata(&body, "other").is_none());
        body["accounts"]["target"]["entitlement"]["cancels_at"] = json!("2027-01-28T07:00:00Z");
        assert_eq!(
            select_billing_metadata(&body, "target")
                .unwrap()
                .billing
                .unwrap()
                .kind,
            "cancel"
        );
        body["accounts"]["target"]["account"]["plan_type"] = json!("free");
        assert!(select_billing_metadata(&body, "target")
            .unwrap()
            .billing
            .is_none());
        body["accounts"]["target"]["account"]["account_id"] = json!("other");
        assert!(select_billing_metadata(&body, "target").is_none());
    }

    #[test]
    fn explicit_account_deadline() {
        let obs = observation(
            json!({"accounts":[{"id":"target","plan_type":"plus",
            "chatgpt_subscription_active_until":1798758400}]}),
            "target",
        );
        assert_eq!(obs.active_until_ms, Some(1798758400000));
        assert_eq!(subscription_instant("2026-01-01"), None);
    }

    #[test]
    fn accounts_metadata_missing_or_mismatched_is_not_expired_or_free() {
        for fixture in [
            json!({"accounts":[{"id":"target"}]}),
            json!({"accounts":[{"id":"wrong","plan_type":"plus"}]}),
            json!({"accounts":[{"id":"target","plan_type":"free"},{"id":"target","plan_type":"plus"}]}),
            json!({"accounts":{"target":{"account":{"account_id":"wrong","plan_type":"plus"}}}}),
            json!({"accounts":[{"id":"target","plan_type":"plus","is_deactivated":true}]}),
            json!({"accounts":[{"id":"target","plan_type":"plus","can_access_with_session":false}]}),
        ] {
            let obs = observation(fixture, "target");
            assert_eq!(obs.status, "unknown");
            assert!(obs.plan_type.is_none());
            assert!(obs.last_confirmed_at.is_none());
        }
        let network =
            SubscriptionObservation::from_metadata(Err("offline".into()), "1798500000000".into());
        assert_eq!(network.status, "unavailable");
        assert!(network.plan_type.is_none());
        assert!(network.last_confirmed_at.is_none());
    }
}

#[cfg(test)]
#[test]
fn numeric_and_malformed_subscription_dates_do_not_break_older_profiles() {
    let mut value = serde_json::json!({
        "email": "fixture@example.invalid",
        "planType": "team",
        "subscriptionActiveUntil": 1_798_758_400_000_u64
    });
    let account: AccountProfile = serde_json::from_value(value.clone()).unwrap();
    assert_eq!(
        account.subscription_active_until.as_deref(),
        Some("1798758400000")
    );
    value["subscriptionActiveUntil"] = serde_json::json!({"unknown":true});
    let account: AccountProfile = serde_json::from_value(value).unwrap();
    assert!(account.subscription_active_until.is_none());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_auth_json(id_token: &str) -> String {
        format!(
            r#"{{
  "OPENAI_API_KEY": null,
  "tokens": {{
    "id_token": "{}",
    "access_token": "access",
    "refresh_token": "refresh",
    "account_id": "account"
  }},
  "last_refresh": "2026-03-27T00:00:00.000Z"
}}"#,
            id_token
        )
    }

    #[test]
    fn empty_codex_path_falls_back_to_default() {
        assert_eq!(normalize_codex_command_input(None), "codex");
        assert_eq!(
            normalize_codex_command_input(Some("   ".to_string())),
            "codex"
        );
    }

    #[test]
    fn surrounding_quotes_are_removed_from_codex_path() {
        assert_eq!(
            normalize_codex_command_input(Some(
                "\"C:\\Program Files\\OpenAI\\codex.exe\"".to_string(),
            )),
            r"C:\Program Files\OpenAI\codex.exe"
        );
        assert_eq!(
            normalize_codex_command_input(Some(
                "'C:\\Program Files\\OpenAI\\codex.exe'".to_string(),
            )),
            r"C:\Program Files\OpenAI\codex.exe"
        );
    }

    #[test]
    fn timeout_seconds_have_reasonable_floor() {
        assert_eq!(
            normalize_login_timeout_seconds(None),
            DEFAULT_LOGIN_TIMEOUT_SECONDS
        );
        assert_eq!(
            normalize_login_timeout_seconds(Some(0)),
            DEFAULT_LOGIN_TIMEOUT_SECONDS
        );
        assert_eq!(normalize_login_timeout_seconds(Some(5)), 30);
        assert_eq!(normalize_login_timeout_seconds(Some(120)), 120);
    }

    #[test]
    fn auth_change_detection_checks_content_and_mtime() {
        let old = AuthSnapshot {
            modified: None,
            content: Some("old".to_string()),
        };
        let same = AuthSnapshot {
            modified: None,
            content: Some("old".to_string()),
        };
        let changed = AuthSnapshot {
            modified: None,
            content: Some("new".to_string()),
        };

        assert!(!auth_snapshot_changed(&old, &same));
        assert!(auth_snapshot_changed(&old, &changed));
    }

    #[test]
    fn login_auth_validation_requires_id_token() {
        assert!(validate_login_auth_json(&sample_auth_json("token")).is_ok());
        assert!(validate_login_auth_json(&sample_auth_json("")).is_err());
        assert!(validate_login_auth_json("{\"tokens\":{}}").is_err());
    }

    #[test]
    fn direct_invocation_is_used_for_explicit_exe_path() {
        let invocation = resolve_login_invocation(Some(r"C:\tools\codex.exe".to_string()))
            .expect("should build invocation");

        assert_eq!(invocation.program, r"C:\tools\codex.exe");
        assert_eq!(invocation.args, vec!["login".to_string()]);
        assert_eq!(invocation.mode, LoginCommandMode::Direct);
    }

    #[test]
    fn powershell_invocation_is_used_for_ps1_path() {
        let invocation = resolve_login_invocation(Some(r"C:\tools\codex.ps1".to_string()))
            .expect("should build invocation");

        assert_eq!(invocation.program, "powershell");
        assert_eq!(invocation.mode, LoginCommandMode::PowerShell);
        assert!(invocation.args.iter().any(|arg| arg == "login"));
    }

    #[test]
    fn tray_close_behavior_defaults_to_ask() {
        assert_eq!(normalize_tray_close_behavior(None), "ask");
        assert_eq!(normalize_tray_close_behavior(Some("unknown")), "ask");
        assert_eq!(normalize_tray_close_behavior(Some("tray")), "tray");
        assert_eq!(normalize_tray_close_behavior(Some("exit")), "exit");
    }

    #[test]
    fn tray_account_title_includes_quota_summary() {
        let account = AccountSnapshot {
            id: "1".to_string(),
            alias: "测试账号".to_string(),
            account_info: AccountProfile {
                email: "test@example.com".to_string(),
                plan_type: "team".to_string(),
                account_id: None,
                user_id: None,
                account_user_id: None,
                account_structure: None,
                workspace_name: Some("团队空间".to_string()),
                subscription_active_until: Some("2026-04-26T13:24:00Z".to_string()),
                subscription_reference_plan_type: None,
                subscription_recorded_at: None,
                organizations: None,
            },
            usage_info: Some(UsageSnapshot {
                status: Some("ok".to_string()),
                message: None,
                plan_type: Some("team".to_string()),
                context_window: None,
                five_hour_limit: Some(QuotaWindow {
                    percent_left: 46.0,
                    reset_time: "0".to_string(),
                    reset_at_ms: None,
                }),
                weekly_limit: Some(QuotaWindow {
                    percent_left: 84.0,
                    reset_time: "0".to_string(),
                    reset_at_ms: None,
                }),
                code_review_limit: None,
                last_updated: Some("0".to_string()),
                source_file: None,
                subscription: None,
            }),
            is_active: true,
            created_at: "0".to_string(),
            updated_at: "0".to_string(),
        };

        assert_eq!(
            build_tray_account_title(&account),
            "test@example.com / 团队空间"
        );
        assert_eq!(
            build_tray_account_detail(&account),
            format!(
                "5H 46%  周 84%  审查 --  计划待确认 · 记录至 {}",
                chrono::DateTime::parse_from_rfc3339("2026-04-26T13:24:00Z")
                    .unwrap()
                    .with_timezone(&chrono::Local)
                    .format("%Y-%m-%d %H:%M:%S")
            )
        );
    }

    #[test]
    fn parse_rate_limits_supports_free_plan_weekly_only_window() {
        let value = serde_json::json!({
            "allowed": true,
            "limit_reached": false,
            "primary_window": {
                "used_percent": 0,
                "limit_window_seconds": 604800,
                "reset_after_seconds": 604800,
                "reset_at": 1777128605
            },
            "secondary_window": null
        });

        let parsed = parse_rate_limits(&value).expect("should parse free weekly-only usage");

        assert!(parsed.five_hour.is_none());
        assert_eq!(
            parsed
                .weekly
                .as_ref()
                .expect("weekly limit should exist")
                .percent_left,
            100.0
        );
    }

    #[test]
    fn parse_rate_limits_keeps_dual_window_behavior() {
        let value = serde_json::json!({
            "primary_window": {
                "used_percent": 12,
                "limit_window_seconds": 18000,
                "reset_at": 1777000000
            },
            "secondary_window": {
                "used_percent": 34,
                "limit_window_seconds": 604800,
                "reset_at": 1777600000
            }
        });

        let parsed = parse_rate_limits(&value).expect("should parse dual window usage");

        assert_eq!(
            parsed
                .five_hour
                .as_ref()
                .expect("five hour limit should exist")
                .percent_left,
            88.0
        );
        assert_eq!(
            parsed
                .weekly
                .as_ref()
                .expect("weekly limit should exist")
                .percent_left,
            66.0
        );
    }

    #[test]
    fn tray_usage_preserves_absolute_reset_time_and_reads_legacy_display_time() {
        let five_hour = 1_777_008_543_210;
        let weekly = 1_777_608_543_210;
        let review = 1_777_208_543_210;
        let result = UsageResult {
            status: "ok".to_string(),
            message: None,
            plan_type: Some("plus".to_string()),
            usage: Some(UsageData {
                five_hour_percent_left: Some(83.0),
                five_hour_reset_time_ms: Some(five_hour),
                weekly_percent_left: Some(44.0),
                weekly_reset_time_ms: Some(weekly),
                code_review_percent_left: Some(22.0),
                code_review_reset_time_ms: Some(review),
                last_updated: "1777000000000".to_string(),
                source_file: None,
            }),
            subscription: None,
        };
        let saved = serde_json::to_value(snapshot_from_usage(&result)).unwrap();
        for (key, reset) in [
            ("fiveHourLimit", five_hour),
            ("weeklyLimit", weekly),
            ("codeReviewLimit", review),
        ] {
            assert_eq!(saved[key]["resetAtMs"], reset);
            assert_eq!(
                saved[key]["resetTime"],
                format_usage_reset_time(reset).unwrap()
            );
        }

        let legacy = serde_json::json!({
            "fiveHourLimit": { "percentLeft": 47.0, "resetTime": "11:35" },
            "weeklyLimit": { "percentLeft": 68.0, "resetTime": "04-24 10:10" }
        });
        let restored: UsageSnapshot = serde_json::from_value(legacy).unwrap();
        let weekly = restored.weekly_limit.unwrap();
        assert_eq!(weekly.reset_time, "04-24 10:10");
        assert_eq!(weekly.reset_at_ms, None);
        let five_hour = restored.five_hour_limit.unwrap();
        assert_eq!(five_hour.reset_time, "11:35");
        assert_eq!(five_hour.reset_at_ms, None);
        assert!(serde_json::to_value(five_hour)
            .unwrap()
            .get("resetAtMs")
            .is_none());
    }

    #[test]
    fn tray_account_detail_skips_missing_five_hour_limit() {
        let account = AccountSnapshot {
            id: "1".to_string(),
            alias: "免费账号".to_string(),
            account_info: AccountProfile {
                email: "free@example.com".to_string(),
                plan_type: "free".to_string(),
                account_id: None,
                user_id: None,
                account_user_id: None,
                account_structure: None,
                workspace_name: None,
                subscription_active_until: None,
                subscription_reference_plan_type: None,
                subscription_recorded_at: None,
                organizations: None,
            },
            usage_info: Some(UsageSnapshot {
                status: Some("ok".to_string()),
                message: None,
                plan_type: Some("free".to_string()),
                context_window: None,
                five_hour_limit: None,
                weekly_limit: Some(QuotaWindow {
                    percent_left: 100.0,
                    reset_time: "04-24 10:10".to_string(),
                    reset_at_ms: None,
                }),
                code_review_limit: Some(QuotaWindow {
                    percent_left: 100.0,
                    reset_time: "10:10".to_string(),
                    reset_at_ms: None,
                }),
                last_updated: Some("0".to_string()),
                source_file: None,
                subscription: None,
            }),
            is_active: false,
            created_at: "0".to_string(),
            updated_at: "0".to_string(),
        };

        assert_eq!(
            build_tray_account_detail(&account),
            "周 100%  审查 100%  计划待确认"
        );
    }

    #[test]
    fn per_account_refresh_boundaries() {
        let now = 1798758400000;
        let mut account = AccountSnapshot {
            id: "a".into(),
            alias: "a".into(),
            is_active: false,
            created_at: String::new(),
            updated_at: String::new(),
            account_info: AccountProfile::default(),
            usage_info: Some(UsageSnapshot {
                status: Some("ok".into()),
                subscription: Some(SubscriptionObservation::from_metadata(
                    Ok(None),
                    now.to_string(),
                )),
                ..Default::default()
            }),
        };
        assert!(!account_due(&account, 30, now + 60_000));
        account.is_active = true;
        assert!(account_due(&account, 30, now + 60_000));
        account.account_info.subscription_active_until = Some((now + 3000).to_string());
        assert!(!account_due(&account, 30, now + 4000));
        assert!(account_due(&account, 30, now + 5000));
        assert!(!account_due(&account, 0, now + 5000));
        account.account_info.subscription_active_until = Some(now.to_string());
        assert!(!account_due(&account, 30, now + 5000));
    }

    #[test]
    fn background_auto_refresh_runs_immediately_and_respects_interval() {
        assert!(should_run_background_auto_refresh(30, 0, 1));
        assert!(!should_run_background_auto_refresh(0, 0, 1));
        assert!(!should_run_background_auto_refresh(30, 60_000, 1_800_000));
        assert!(should_run_background_auto_refresh(30, 60_000, 1_900_000));
    }
}

#[test]
fn regional_languages_and_tray_labels() {
    assert_eq!(resolve_locale("zh-Hant-HK"), "zh-TW");
    assert_eq!(resolve_locale("zh-SG"), "zh-CN");
    assert_eq!(resolve_locale("pt-BR"), "pt");
    assert_eq!(resolve_locale("unknown"), "en");
    assert_eq!(app_title("ja"), "Codex Deck · アカウント");
    for labels in tray_catalog().as_object().unwrap().values() {
        assert!(labels
            .as_object()
            .unwrap()
            .values()
            .all(|v| v.as_str().is_some_and(|s| !s.trim().is_empty())));
    }
}
