use crate::accounts::Preferences;

#[tauri::command]
pub(crate) fn system_language() -> String {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Globalization::{GetUserDefaultUILanguage, LCIDToLocaleName};
        let mut name = [0u16; 85];
        let size = unsafe {
            LCIDToLocaleName(GetUserDefaultUILanguage() as u32, name.as_mut_ptr(), 85, 0)
        };
        if size > 1 {
            return String::from_utf16_lossy(&name[..size as usize - 1]);
        }
    }
    "en".into()
}

pub(crate) fn tray_catalog() -> &'static serde_json::Value {
    static LANGS: std::sync::OnceLock<serde_json::Value> = std::sync::OnceLock::new();
    LANGS.get_or_init(|| {
        serde_json::from_str(include_str!(concat!(env!("OUT_DIR"), "/tray.json"))).unwrap()
    })
}

pub(crate) fn resolve_locale(tag: &str) -> String {
    let lower = tag.to_ascii_lowercase().replace('_', "-");
    let base = lower.split('-').next().unwrap_or("");
    if base == "zh" {
        if lower
            .split('-')
            .any(|part| matches!(part, "tw" | "hk" | "mo" | "hant"))
        {
            return "zh-TW".into();
        }
        return "zh-CN".into();
    }
    if tray_catalog().get(base).is_some() {
        base.into()
    } else {
        "en".into()
    }
}

pub(crate) fn locale(config: &Preferences) -> String {
    match config.language.as_deref() {
        None | Some("system") => resolve_locale(&system_language()),
        Some(tag) => resolve_locale(tag),
    }
}

pub(crate) fn tr(code: &str, key: &'static str) -> &'static str {
    tray_catalog()[code][key].as_str().unwrap_or(key)
}

pub(crate) fn app_title(code: &str) -> String {
    format!("Codex Deck · {}", tr(code, "账号台"))
}
