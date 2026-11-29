#![deny(clippy::unwrap_used)]
#![deny(clippy::expect_used)]

pub mod ai;
pub mod content;
pub mod echo;
pub mod error;
pub mod executor;
pub mod history;
pub mod secrets;
pub mod storage;
pub mod watcher;
pub mod windows_fs;

pub use ai::{parse_json_list_payload, parse_json_payload, run_ai_pipeline, test_ai_connection};
pub use content::{
    extract_file_content_preview, supports_content_extraction, ContentExtractOptions,
};
pub use echo::EchoSuppressor;
pub use error::EngineError;
pub use executor::{
    collect_existing_subfolders, execute_folder_by_id_with_ai_on_disk, execute_folder_once,
    execute_folder_with_ai_once, execute_planned_actions, execute_planned_actions_with_context,
    resolve_content_extract_options, run_dry_run_on_disk, run_dry_run_with_ai_on_disk, undo_batch,
    undo_entry, BatchExecutionReport, BatchUndoReport, LockedFileSkipped,
};
pub use history::{HistoryEntry, HistoryFilter, HistoryStatus, HistoryStore, NewHistoryEntry};
pub use secrets::{
    mask_api_key, slot_account_name, AiKeyStatusDto, InMemorySecretStore, SecretProvider,
    WindowsCredentialStore, KEYRING_SERVICE_NAME,
};
pub use storage::{load_or_init_rules_config, save_rules_config, AppDataPaths};
pub use watcher::{
    start_watcher_engine, EngineEvent, EngineRuntimeStats, WatcherConfig, WatcherHandle,
};
pub use windows_fs::{
    copy_file_safely, move_file_with_fallback, move_via_staged_copy_with_collision,
    probe_file_unlocked, scan_folder_snapshots, scan_folder_snapshots_with_options, snapshot_file,
    snapshot_file_with_content, wait_until_unlocked, LockProbeResult, RetryPolicy, UnlockOutcome,
};
