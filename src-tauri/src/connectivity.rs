use crate::network_proxy;
use crate::profile::{fixture_root, profile_home};

#[tauri::command]
pub(crate) async fn get_proxy_status(
    proxy_enabled: Option<bool>,
    proxy_url: Option<String>,
    proxy_mode: Option<String>,
) -> Result<network_proxy::Status, String> {
    network_proxy::status(
        proxy_mode,
        proxy_enabled,
        proxy_url,
        fixture_root()?.is_some(),
    )
    .await
}

#[tauri::command]
pub(crate) fn sync_codex_proxy_env(
    proxy_enabled: Option<bool>,
    proxy_url: Option<String>,
    proxy_mode: Option<String>,
) -> Result<network_proxy::SyncResult, String> {
    network_proxy::sync_env(profile_home()?, proxy_mode, proxy_enabled, proxy_url)
}
