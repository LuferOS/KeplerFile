#![deny(clippy::unwrap_used)]
#![deny(clippy::expect_used)]

pub mod echo;
pub mod error;
pub mod executor;
pub mod history;
pub mod storage;
pub mod watcher;
pub mod windows_fs;

pub use echo::EchoSuppressor;
pub use error::EngineError;
pub use executor::{
    execute_folder_once, execute_planned_actions, run_dry_run_on_disk, undo_batch, undo_entry,
    BatchExecutionReport, BatchUndoReport, LockedFileSkipped,
};
pub use history::{HistoryEntry, HistoryFilter, HistoryStatus, HistoryStore, NewHistoryEntry};
pub use storage::{load_or_init_rules_config, save_rules_config, AppDataPaths};
pub use watcher::{
    start_watcher_engine, EngineEvent, EngineRuntimeStats, WatcherConfig, WatcherHandle,
};
pub use windows_fs::{
    copy_file_safely, move_file_with_fallback, move_via_staged_copy_with_collision,
    probe_file_unlocked, scan_folder_snapshots, snapshot_file, wait_until_unlocked,
    LockProbeResult, RetryPolicy, UnlockOutcome,
};
