#![deny(clippy::unwrap_used)]
#![deny(clippy::expect_used)]

mod commands;
mod error;
mod lifecycle;
mod state;
mod updater;

use std::sync::atomic::AtomicBool;
use std::sync::Mutex as StdMutex;
use std::time::Duration;

use keplerfile_engine::{
    load_or_init_rules_config, start_watcher_engine, AppDataPaths, HistoryStore, WatcherConfig,
};
use tauri::Manager;
use tauri_plugin_autostart::MacosLauncher;
use tokio::sync::Mutex as AsyncMutex;

use crate::lifecycle::{
    handle_run_event, handle_window_event, open_or_focus_main_window, setup_tray,
    spawn_engine_event_forwarder,
};
use crate::state::AppState;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let start_in_background = std::env::args().any(|arg| arg == "--background");

    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if !args.iter().any(|arg| arg == "--background") {
                let _ = open_or_focus_main_window(app);
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec!["--background"]),
        ))
        .setup(move |app| {
            let data_paths = AppDataPaths::resolve_default()
                .map_err(|err| Box::new(err) as Box<dyn std::error::Error>)?;
            let initial_config = load_or_init_rules_config(&data_paths.rules_path)
                .map_err(|err| Box::new(err) as Box<dyn std::error::Error>)?;
            let history = HistoryStore::open(&data_paths.history_db_path)
                .map_err(|err| Box::new(err) as Box<dyn std::error::Error>)?;
            let initial_paused = initial_config.global_paused;

            let watcher_cfg = WatcherConfig {
                debounce_duration: Duration::from_millis(initial_config.debounce_ms.max(50)),
                ..WatcherConfig::default()
            };
            let watcher = tauri::async_runtime::block_on(async {
                start_watcher_engine(initial_config.clone(), history.clone(), watcher_cfg)
            })
            .map_err(|err| Box::new(err) as Box<dyn std::error::Error>)?;

            let app_state = AppState {
                data_paths,
                config: AsyncMutex::new(initial_config),
                is_paused: AtomicBool::new(initial_paused),
                explicit_exit: AtomicBool::new(false),
                pending_open_dry_run: AtomicBool::new(false),
                pending_update: AsyncMutex::new(None),
                history,
                watcher,
                tray_toggle_item: StdMutex::new(None),
            };

            app.manage(app_state);
            setup_tray(app.handle(), initial_paused)?;
            spawn_engine_event_forwarder(app.handle().clone());

            if !start_in_background {
                open_or_focus_main_window(app.handle())?;
            }

            Ok(())
        })
        .on_window_event(handle_window_event)
        .invoke_handler(tauri::generate_handler![
            commands::get_app_status,
            commands::consume_pending_open_dry_run,
            commands::get_config,
            commands::save_config,
            commands::validate_rule,
            commands::import_rules_json,
            commands::export_rules_json,
            commands::import_rules_from_file,
            commands::export_rules_to_file,
            commands::set_watcher_paused,
            commands::run_dry_run,
            commands::execute_folder_now,
            commands::add_folder_exclusion,
            commands::remove_folder_exclusion,
            commands::get_history,
            commands::undo_entry,
            commands::undo_batch,
            commands::reveal_in_explorer,
            commands::open_data_dir,
            commands::open_external_url,
            commands::get_autostart_enabled,
            commands::set_autostart_enabled,
            commands::set_ai_api_key,
            commands::clear_ai_api_key,
            commands::get_ai_key_status,
            commands::test_ai_connection,
            updater::check_for_updates,
            updater::ignore_update_version,
            updater::install_available_update,
        ]);

    let Ok(app) = builder.build(tauri::generate_context!()) else {
        return;
    };

    app.run(handle_run_event);
}
