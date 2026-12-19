mod applog;
mod blocking;
mod bot;
mod cloud;
mod commands;
mod keystore;
mod net;
mod profile;
mod scheduler;
mod state;
mod sync;
mod tray;
mod watch;

use tauri::{Manager, WindowEvent};

pub(crate) fn show_main_window(app: &tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let mut builder = tauri::Builder::default();
    // Test profiles drop the single-instance guard: running parallel copies
    // is the whole point of a profile (the guard keys on the app identifier,
    // which profiles cannot change). Ordinary runs register it as before.
    if profile::profile().is_none() {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_main_window(app);
        }));
    }
    builder
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--minimized"]),
        ))
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::set_tray_labels,
            commands::onboarding_status,
            commands::recovery_key,
            commands::complete_onboarding,
            commands::set_current_user,
            commands::get_settings,
            commands::set_setting,
            commands::entity_list,
            commands::entity_delete,
            commands::entity_restore,
            commands::user_upsert,
            commands::account_upsert,
            commands::category_upsert,
            commands::category_delete,
            commands::transaction_upsert,
            commands::transaction_list,
            commands::transaction_days,
            commands::dashboard,
            commands::analytics_summary,
            commands::analytics_monthly,
            commands::journal,
            commands::goal_upsert,
            commands::goal_reorder,
            commands::reminder_upsert,
            commands::reminder_resolve,
            commands::reminders_due,
            commands::pin_set,
            commands::pin_verify,
            commands::pin_clear,
            commands::pin_enabled,
            commands::backup_create,
            commands::backup_list,
            commands::backup_restore,
            commands::attachment_add,
            commands::attachment_path,
            commands::export_xlsx,
            commands::rates_latest,
            commands::convert_at,
            commands::fx_suggest,
            commands::rates_overview,
            commands::rates_refresh,
            commands::tg_connect,
            commands::tg_disconnect,
            commands::tg_status,
            commands::tg_pair_code,
            commands::device_pair_code,
            commands::pairing_requests,
            commands::pairing_decide,
            commands::pair_to_host,
            commands::sync_status,
            commands::cloud_status,
            commands::cloud_upload,
            commands::cloud_connect,
            commands::cloud_connect_replace,
            commands::cloud_join,
            commands::cloud_tg_link_code,
            commands::cloud_tg_status,
            commands::cloud_tg_unlink,
            commands::cloud_settings_get,
            commands::cloud_setting_set,
            commands::sync_now,
            commands::devices_list,
            commands::discover_hosts,
            commands::host_addresses,
            commands::conflict_list,
            commands::conflict_resolve,
            commands::join_host,
            commands::db_status,
            commands::startup_error,
            commands::unlock_db,
        ])
        .setup(|app| {
            // A test profile brands its window so parallel copies are easy
            // to tell apart on screen and in the taskbar.
            if let Some(p) = profile::profile() {
                if let Some(w) = app.get_webview_window("main") {
                    if let Ok(title) = w.title() {
                        let _ = w.set_title(&format!("{title} — {p}"));
                    }
                }
            }
            applog::init(app.handle());
            finance_engine::install_log_sink(crate::applog::append);
            let state = match state::init_db(app) {
                Ok(s) => s,
                Err(e) if e == "db_locked" => {
                    // Db exists but the keyring lost its key — the window shows
                    // the recovery-key screen; no state is managed. The tray is
                    // still needed: the close button only hides the window.
                    tray::create(app.handle())?;
                    show_main_window(app.handle());
                    return Ok(());
                }
                Err(e) => {
                    // Corrupt db / failed migration: keep the app alive so the
                    // UI can show the error screen (backup restore etc.) and
                    // log the cause for support. Never log secrets.
                    applog::append("startup.log", &e);
                    app.manage(state::StartupError(e));
                    tray::create(app.handle())?;
                    show_main_window(app.handle());
                    return Ok(());
                }
            };
            app.manage(state);
            sync::migrate_device_token(app.state::<state::AppState>().inner());
            sync::prune_conflicts(app.state::<state::AppState>().inner());
            tray::create(app.handle())?;
            scheduler::start(app.handle().clone());
            scheduler::start_notifications(app.handle().clone());
            // Cloud clients run no local bot: the server polls Telegram for
            // the whole family and delivers notifications itself.
            if !cloud::is_cloud(&app.state::<state::AppState>().db) {
                bot::start_polling(app.handle().clone());
            }
            sync::start_host(app.handle());
            sync::start_client(app.handle().clone());
            {
                let handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    if let Some(state) = handle.try_state::<state::AppState>() {
                        cloud::refresh_canonical_url(&state).await;
                    }
                });
            }
            watch::start(app.handle().clone());
            if std::env::args().any(|a| a == "--minimized") {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.hide();
                }
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
