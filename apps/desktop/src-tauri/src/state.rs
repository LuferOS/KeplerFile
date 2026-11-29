use std::sync::atomic::AtomicBool;
use std::sync::Mutex as StdMutex;

use keplerfile_core::RulesConfig;
use keplerfile_engine::{AppDataPaths, HistoryStore, WatcherHandle};
use tauri::menu::MenuItem;
use tauri::Wry;
use tauri_plugin_updater::Update;
use tokio::sync::Mutex as AsyncMutex;

pub struct AppState {
    pub data_paths: AppDataPaths,
    pub config: AsyncMutex<RulesConfig>,
    pub is_paused: AtomicBool,
    pub explicit_exit: AtomicBool,
    pub pending_open_dry_run: AtomicBool,
    pub pending_update: AsyncMutex<Option<Update>>,
    pub history: HistoryStore,
    pub watcher: WatcherHandle,
    pub tray_toggle_item: StdMutex<Option<MenuItem<Wry>>>,
}
