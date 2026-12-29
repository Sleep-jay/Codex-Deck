use crate::account_store;
use crate::accounts::{
    load_accounts_store_data, snapshot_from_usage, AccountSnapshot, DeckSnapshot,
};
use crate::billing::SubscriptionObservation;
use crate::clock::{now_epoch_ms_string, now_epoch_ms_u64, subscription_instant};
use crate::quotas::UsageResult;
use crate::usage_refresh;
use crate::window::refresh_tray_menu_internal;
use serde::Serialize;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, Runtime};

#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BackgroundUsageRefreshedPayload {
    pub(crate) updated_count: usize,
    pub(crate) finished_at: String,
}

const MINUTE: u64 = 60_000;
const SETTLE: u64 = 2_000;

#[derive(Debug, PartialEq)]
enum Poll {
    Disabled,
    Now,
    At(u64),
}

impl Poll {
    fn due(self, now: u64) -> bool {
        match self {
            Self::Disabled => false,
            Self::Now => true,
            Self::At(time) => time <= now,
        }
    }
    fn cadence(minutes: u64, checked: u64) -> Self {
        match (minutes, checked) {
            (0, _) => Self::Disabled,
            (_, 0) => Self::Now,
            _ => Self::At(checked.saturating_add(minutes.saturating_mul(MINUTE))),
        }
    }
}

// Choose the first upcoming event. A snapshot taken after a reset consumes
// that boundary; a paid plan awaiting a date gets a bounded retry cadence.
fn next_check(account: &AccountSnapshot, minutes: u64, now: u64) -> Poll {
    if minutes == 0 {
        return Poll::Disabled;
    }
    let Some(usage) = account.usage_info.as_ref() else {
        return Poll::Now;
    };
    let Some(obs) = usage.subscription.as_ref() else {
        return Poll::Now;
    };
    let Ok(checked) = obs.checked_at.parse::<u64>() else {
        return Poll::Now;
    };
    if !obs.billing_checked
        || checked == 0
        || checked > now.saturating_add(MINUTE)
        || account
            .account_info
            .subscription_recorded_at
            .is_some_and(|at| at > checked && at <= now)
    {
        return Poll::Now;
    }
    let expiry = obs.active_until_ms.or_else(|| {
        account
            .account_info
            .subscription_active_until
            .as_deref()
            .and_then(subscription_instant)
    });
    let waiting = expiry.is_some_and(|ts| ts <= now as i64)
        && obs.plan_type.as_deref().is_some_and(|p| p != "free");
    let period = match usage.status.as_deref() {
        Some("ok") if account.is_active => 1,
        Some("error") => minutes.min(5),
        _ if waiting || obs.status == "unavailable" => minutes.min(5),
        _ => minutes,
    };
    let cadence = Poll::cadence(period, checked);
    let Poll::At(next) = cadence else {
        return cadence;
    };
    let reset = [
        &usage.five_hour_limit,
        &usage.weekly_limit,
        &usage.code_review_limit,
    ]
    .into_iter()
    .flatten()
    .filter_map(|v| v.reset_at_ms)
    .chain(expiry)
    .filter_map(|ms| u64::try_from(ms).ok())
    .filter(|&ms| ms > checked && ms < 4_102_444_800_000)
    .map(|ms| ms + SETTLE)
    .min();
    Poll::At(reset.map_or(next, |t| t.min(next)))
}

pub(crate) fn account_due(account: &AccountSnapshot, minutes: u64, now: u64) -> bool {
    next_check(account, minutes, now).due(now)
}

#[cfg(test)]
pub(crate) fn should_run_background_auto_refresh(minutes: u64, checked: u64, now: u64) -> bool {
    Poll::cadence(minutes, checked).due(now)
}

#[test]
fn cadence_handles_limits() {
    assert_eq!(Poll::cadence(0, 0), Poll::Disabled);
    assert_eq!(Poll::cadence(u64::MAX, 1), Poll::At(u64::MAX));
    assert!(!Poll::At(42).due(41));
    assert!(Poll::At(42).due(42));
}

pub(crate) async fn refresh_accounts_usage_in_background<R: Runtime>(
    app: &AppHandle<R>,
    store: DeckSnapshot,
) -> Result<usize, String> {
    if store.accounts.is_empty() {
        return Ok(0);
    }

    let mut updated_count = 0usize;
    let mut queued = store.accounts.into_iter();
    let mut jobs = tokio::task::JoinSet::new();
    loop {
        while jobs.len() < usage_refresh::MAX_BACKGROUND {
            let Some(account) = queued.next() else { break };
            let proxy_enabled = store.config.proxy_enabled;
            let proxy_url = store.config.proxy_url.clone();
            let proxy_mode = store.config.proxy_mode.clone();
            jobs.spawn(async move {
                let started = now_epoch_ms_u64() as i64;
                let result = usage_refresh::request(
                    account.id.clone(),
                    proxy_enabled,
                    proxy_url,
                    proxy_mode,
                )
                .await;
                (account.id, started, result)
            });
        }
        let Some(job) = jobs.join_next().await else {
            break;
        };
        let (account_id, started, result) = match job {
            Ok(finished) => finished,
            Err(_) => {
                log::warn!("一项后台用量请求被中断。");
                continue;
            }
        };
        let mut result = match result {
            Ok(result) => result,
            Err(error) => UsageResult {
                status: "error".to_string(),
                message: Some(error),
                plan_type: None,
                usage: None,
                subscription: None,
            },
        };

        if result.subscription.is_none() {
            result.subscription = Some(SubscriptionObservation::from_metadata(
                Err("offline".into()),
                started.to_string(),
            ));
        }
        let summary =
            serde_json::to_value(snapshot_from_usage(&result)).map_err(|e| e.to_string())?;
        let saved = account_store::write(move |path| {
            account_store::update_usage(path, &account_id, summary, Some(started))
        })
        .await;
        if let Err(error) = saved {
            log::warn!("后台用量保存失败: {}", error);
            continue;
        }
        if result.status == "ok" {
            updated_count += 1;
        }

        if let Some(window) = app.get_webview_window("main") {
            let _ = window.emit(
                "background-usage-refreshed",
                BackgroundUsageRefreshedPayload {
                    updated_count,
                    finished_at: now_epoch_ms_string(),
                },
            );
        }
    }
    refresh_tray_menu_internal(app)?;
    Ok(updated_count)
}

async fn tick<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    let mut store = tokio::task::spawn_blocking(load_accounts_store_data)
        .await
        .map_err(|e| e.to_string())??;
    let interval = store.config.auto_refresh_interval.unwrap_or(30);
    let now = now_epoch_ms_u64();
    store.accounts.retain(|a| account_due(a, interval, now));
    store.accounts.sort_by_key(|a| !a.is_active);
    if !store.accounts.is_empty() {
        refresh_accounts_usage_in_background(app, store).await?;
    }
    Ok(())
}

// A single consumer owns the timer. Never overlap ticks or replay a backlog on wake.
pub(crate) fn start_background_auto_refresh<R: Runtime>(app: &AppHandle<R>) {
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut timer = tokio::time::interval(Duration::from_secs(10));
        timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            timer.tick().await;
            if let Err(err) = tick(&handle).await {
                log::warn!("Background sync: {err}");
            }
        }
    });
}
