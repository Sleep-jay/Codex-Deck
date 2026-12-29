mod account_store;
mod accounts;
mod billing;
mod clock;
mod connectivity;
mod five_hour;
#[cfg(windows)]
mod instance;
mod language;
mod login;
mod network_proxy;
mod persistence;
mod profile;
mod quotas;
#[cfg(test)]
mod regression;
mod scheduler;
mod session_index;
mod session_sync;
mod sessions;
mod usage_api;
mod usage_refresh;
mod window;

mod desktop;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(windows)]
    let Some(activation) = instance::acquire() else {
        return;
    };
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_shell::init())
        .setup(move |app| {
            #[cfg(windows)]
            activation.listen(app.handle().clone());
            if cfg!(debug_assertions) {
                app.handle().plugin(
                    tauri_plugin_log::Builder::default()
                        .level(log::LevelFilter::Info)
                        .build(),
                )?;
            }
            sessions::start_session_watcher(app.handle());
            window::initialize_tray(&app.handle())?;
            scheduler::start_background_auto_refresh(&app.handle());
            five_hour::start(app.handle());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            language::system_language,
            five_hour::five_hour_state,
            five_hour::set_five_hour_auto,
            five_hour::send_five_hour,
            accounts::load_accounts_store,
            accounts::save_accounts_store,
            accounts::update_account_usage,
            accounts::update_login_reference,
            accounts::set_active_account,
            profile::read_codex_auth,
            window::refresh_tray_menu,
            window::show_main_window,
            window::hide_to_tray,
            window::exit_application,
            login::start_codex_login,
            login::cancel_codex_login,
            profile::save_account_auth,
            profile::read_account_auth,
            profile::delete_account_auth,
            profile::read_file_content,
            profile::write_file_content,
            profile::get_home_dir,
            accounts::switch_codex_account,
            billing::get_wham_account_metadata,
            usage_api::get_codex_wham_usage,
            connectivity::get_proxy_status,
            connectivity::sync_codex_proxy_env,
            sessions::get_usage_from_sessions,
            sessions::get_bound_usage,
            sessions::get_usage_from_file,
            sessions::get_account_usage,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
