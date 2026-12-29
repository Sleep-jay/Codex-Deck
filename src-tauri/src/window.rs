use crate::accounts::{
    load_accounts_store_data, AccountProfile, AccountSnapshot, DeckSnapshot, QuotaWindow,
};
use crate::billing::SubscriptionObservation;
use crate::clock::{now_epoch_ms_u64, subscription_instant};
use crate::language::{app_title, locale, tr};
use chrono::{Local, TimeZone};
use serde::Serialize;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, Runtime};

const TRAY_ID: &str = "main-tray";
const TRAY_MENU_OPEN_ID: &str = "tray-open";
const TRAY_MENU_EXIT_ID: &str = "tray-exit";
#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TrayAccountSwitchRequest {
    pub(crate) account_id: String,
}

pub(crate) fn normalize_tray_close_behavior(value: Option<&str>) -> &'static str {
    match value.unwrap_or_default() {
        "exit" => "exit",
        "tray" => "tray",
        _ => "ask",
    }
}

pub(crate) fn format_tray_percent(limit: Option<&QuotaWindow>, label: &str) -> String {
    match limit {
        Some(limit) => format!("{} {:.0}%", label, limit.percent_left),
        None => format!("{} --", label),
    }
}

pub(crate) fn normalize_tray_text(value: Option<&str>) -> Option<String> {
    let trimmed = value.unwrap_or_default().trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

pub(crate) fn format_tray_subscription(
    value: Option<&SubscriptionObservation>,
    account: &AccountProfile,
) -> String {
    let now = now_epoch_ms_u64();
    let fresh = value.is_some_and(|s| {
        s.status == "confirmed"
            && s.checked_at.parse::<u64>().ok().is_some_and(|t| {
                now.saturating_sub(t) <= 7_200_000
                    && t <= now
                    && account.subscription_recorded_at.unwrap_or(0) <= t
            })
    });
    let plan = value.and_then(|s| s.plan_type.as_deref());
    let label = match (fresh, plan) {
        (true, Some("free")) => return "Free".into(),
        (true, Some(p)) => p.to_uppercase(),
        (false, Some(p)) => format!("上次 {} · 待确认", p.to_uppercase()),
        _ => "计划待确认".into(),
    };
    let live = value.filter(|_| fresh).and_then(|s| s.active_until_ms);
    let instant = live.or_else(|| {
        account
            .subscription_active_until
            .as_deref()
            .and_then(subscription_instant)
    });
    if let Some(date) = instant.and_then(|ms| Local.timestamp_millis_opt(ms).single()) {
        let source = match value
            .and_then(|s| s.billing.as_ref())
            .map(|b| b.kind.as_str())
        {
            Some("renew") if fresh => "续费时间",
            Some("cancel" | "expire") if fresh => "订阅到期",
            _ => "记录至",
        };
        return format!(
            "{} · {} {}",
            label,
            source,
            date.format("%Y-%m-%d %H:%M:%S")
        );
    }
    if fresh {
        format!("{} · 账期待确认", label)
    } else {
        label
    }
}

pub(crate) fn build_tray_account_title(account: &AccountSnapshot) -> String {
    let email = normalize_tray_text(Some(&account.account_info.email))
        .or_else(|| normalize_tray_text(Some(&account.alias)))
        .unwrap_or_else(|| "未命名账号".to_string());

    let workspace_name = normalize_tray_text(account.account_info.workspace_name.as_deref())
        .filter(|value| value != &email);

    match workspace_name {
        Some(workspace_name) => format!("{} / {}", email, workspace_name),
        None => email,
    }
}

pub(crate) fn build_tray_account_detail(account: &AccountSnapshot) -> String {
    let usage = account.usage_info.as_ref();
    let mut parts = Vec::new();
    if let Some(five_hour_limit) = usage.and_then(|current| current.five_hour_limit.as_ref()) {
        parts.push(format_tray_percent(Some(five_hour_limit), "5H"));
    }
    if let Some(weekly_limit) = usage.and_then(|current| current.weekly_limit.as_ref()) {
        parts.push(format_tray_percent(Some(weekly_limit), "周"));
    }
    let code_review = format_tray_percent(
        usage.and_then(|current| current.code_review_limit.as_ref()),
        "审查",
    );
    let expiry = format_tray_subscription(
        usage.and_then(|value| value.subscription.as_ref()),
        &account.account_info,
    );

    parts.push(code_review);
    parts.push(expiry);
    parts.join("  ")
}

pub(crate) fn show_main_window_internal<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| "主窗口不存在".to_string())?;
    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_focus();
    Ok(())
}

pub(crate) fn hide_to_tray_internal<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| "主窗口不存在".to_string())?;
    window.hide().map_err(|e| e.to_string())
}

pub(crate) fn switch_account_from_tray<R: Runtime>(
    app: &AppHandle<R>,
    account_id: &str,
) -> Result<(), String> {
    // Restore the check mark until the common UI flow has actually switched.
    // This also lets tray requests use the same confirmation and restart options.
    let _ = refresh_tray_menu_internal(app);
    show_main_window_internal(app)?;
    let window = app.get_webview_window("main").ok_or("主窗口不存在")?;
    window
        .emit(
            "tray-account-switch-requested",
            TrayAccountSwitchRequest {
                account_id: account_id.to_string(),
            },
        )
        .map_err(|e| e.to_string())
}

pub(crate) fn localized_detail(account: &AccountSnapshot, code: &str) -> String {
    let mut detail = build_tray_account_detail(account);
    for key in [
        "周",
        "审查",
        "上次 ",
        "计划待确认",
        "账期待确认",
        "待确认",
        "续费时间",
        "订阅到期",
        "记录至",
    ] {
        detail = detail.replace(key, tr(code, key));
    }
    detail
}

pub(crate) fn build_tray_menu<R: Runtime>(
    app: &AppHandle<R>,
    store: &DeckSnapshot,
) -> Result<Menu<R>, String> {
    let code = locale(&store.config);
    let t = |key| tr(&code, key);
    let menu = Menu::new(app).map_err(|e| e.to_string())?;

    let open_item = MenuItem::with_id(
        app,
        TRAY_MENU_OPEN_ID,
        t("打开 Codex Deck"),
        true,
        None::<&str>,
    )
    .map_err(|e| e.to_string())?;
    menu.append(&open_item).map_err(|e| e.to_string())?;

    let separator = PredefinedMenuItem::separator(app).map_err(|e| e.to_string())?;
    menu.append(&separator).map_err(|e| e.to_string())?;

    if store.accounts.is_empty() {
        let empty_item = MenuItem::with_id(
            app,
            "tray-empty",
            t("暂无账号，请先在主界面导入"),
            false,
            None::<&str>,
        )
        .map_err(|e| e.to_string())?;
        menu.append(&empty_item).map_err(|e| e.to_string())?;
    } else {
        for account in &store.accounts {
            let account_item = CheckMenuItem::with_id(
                app,
                format!("account:{}", account.id),
                build_tray_account_title(account),
                true,
                account.is_active,
                None::<&str>,
            )
            .map_err(|e| e.to_string())?;
            menu.append(&account_item).map_err(|e| e.to_string())?;

            let detail_item = MenuItem::with_id(
                app,
                format!("account-detail:{}", account.id),
                localized_detail(account, &code),
                false,
                None::<&str>,
            )
            .map_err(|e| e.to_string())?;
            menu.append(&detail_item).map_err(|e| e.to_string())?;

            let account_separator =
                PredefinedMenuItem::separator(app).map_err(|e| e.to_string())?;
            menu.append(&account_separator).map_err(|e| e.to_string())?;
        }
    }

    let close_behavior_item = MenuItem::with_id(
        app,
        "tray-close-behavior",
        format!(
            "{}{}",
            t("关闭按钮："),
            match normalize_tray_close_behavior(store.config.close_behavior.as_deref()) {
                "exit" => t("直接退出"),
                "tray" => t("最小化到托盘"),
                _ => t("每次询问"),
            }
        ),
        false,
        None::<&str>,
    )
    .map_err(|e| e.to_string())?;
    menu.append(&close_behavior_item)
        .map_err(|e| e.to_string())?;

    let exit_separator = PredefinedMenuItem::separator(app).map_err(|e| e.to_string())?;
    menu.append(&exit_separator).map_err(|e| e.to_string())?;

    let exit_item = MenuItem::with_id(app, TRAY_MENU_EXIT_ID, t("退出"), true, None::<&str>)
        .map_err(|e| e.to_string())?;
    menu.append(&exit_item).map_err(|e| e.to_string())?;

    Ok(menu)
}

pub(crate) fn refresh_tray_menu_internal<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    let tray = app
        .tray_by_id(TRAY_ID)
        .ok_or_else(|| "托盘图标不存在".to_string())?;
    let store = load_accounts_store_data()?;
    let title = app_title(&locale(&store.config));
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.set_title(&title);
    }
    let menu = build_tray_menu(app, &store)?;
    let _ = tray.set_tooltip(Some(title));
    tray.set_menu(Some(menu)).map_err(|e| e.to_string())
}

#[tauri::command]
pub(crate) async fn refresh_tray_menu(app: AppHandle) -> Result<(), String> {
    refresh_tray_menu_internal(&app)
}

#[tauri::command]
pub(crate) fn show_main_window(app: AppHandle) -> Result<(), String> {
    show_main_window_internal(&app)
}

#[tauri::command]
pub(crate) fn hide_to_tray(app: AppHandle) -> Result<(), String> {
    hide_to_tray_internal(&app)
}

#[tauri::command]
pub(crate) fn exit_application(app: AppHandle) -> Result<(), String> {
    app.exit(0);
    Ok(())
}

pub(crate) fn initialize_tray<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    let store = load_accounts_store_data()?;
    let title = app_title(&locale(&store.config));
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.set_title(&title);
    }
    let menu = build_tray_menu(app, &store)?;
    let mut tray_builder = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip(title)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| {
            let menu_id = event.id.as_ref();
            if menu_id == TRAY_MENU_OPEN_ID {
                let _ = show_main_window_internal(app);
                return;
            }
            if menu_id == TRAY_MENU_EXIT_ID {
                app.exit(0);
                return;
            }
            if let Some(account_id) = menu_id.strip_prefix("account:") {
                let _ = switch_account_from_tray(app, account_id);
            }
        })
        .on_tray_icon_event(|tray, event| {
            if matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } | TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                }
            ) {
                let _ = show_main_window_internal(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon().cloned() {
        tray_builder = tray_builder.icon(icon);
    }

    tray_builder.build(app).map_err(|e| e.to_string())?;
    Ok(())
}
