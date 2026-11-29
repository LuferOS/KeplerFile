use std::path::PathBuf;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum EngineError {
    #[error(transparent)]
    Core(#[from] keplerfile_core::CoreError),

    #[error(transparent)]
    Safety(#[from] keplerfile_core::PathSafetyViolation),

    #[error("I/O failure during {context} on '{path}': {source}")]
    Io {
        context: String,
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("SQLite error: {0}")]
    Sqlite(#[from] rusqlite::Error),

    #[error("failed to send '{path}' to Windows Recycle Bin: {message}")]
    Trash { path: PathBuf, message: String },

    #[error("filesystem watcher error: {0}")]
    Watcher(String),

    #[error("database schema version {version} is newer than supported version")]
    UnsupportedSchemaMigration { version: i32 },

    #[error("history entry '{id}' was not found")]
    HistoryEntryNotFound { id: String },

    #[error("history batch '{batch_id}' was not found")]
    BatchNotFound { batch_id: String },

    #[error("history entry '{id}' has already been undone")]
    AlreadyUndone { id: String },

    #[error("history entry '{id}' has status '{status}' and cannot be undone")]
    EntryNotUndoable { id: String, status: String },

    #[error(
        "action '{id}' moved '{source_path}' to the Windows Recycle Bin and must be restored manually from the Recycle Bin"
    )]
    TrashRequiresManualRestore { id: String, source_path: PathBuf },

    #[error("cannot undo because destination file '{path}' no longer exists")]
    UndoDestinationMissing { path: PathBuf },

    #[error(
        "cannot undo because file '{path}' changed size (expected {expected} bytes, found {actual} bytes)"
    )]
    UndoSizeMismatch {
        path: PathBuf,
        expected: u64,
        actual: u64,
    },

    #[error("cannot undo because original path '{source_path}' already exists")]
    UndoSourceCollision { source_path: PathBuf },

    #[error(
        "cross-volume copy verification failed for '{temp_path}': expected {expected} bytes, got {actual} bytes"
    )]
    CrossVolumeSizeVerificationFailed {
        temp_path: PathBuf,
        expected: u64,
        actual: u64,
    },

    #[error("file '{path}' remained locked after {attempts} attempts")]
    FileLockedAfterRetries { path: PathBuf, attempts: u32 },

    #[error("config path error: {0}")]
    Config(String),

    #[error("credential store error: {0}")]
    SecretStore(String),

    #[error("AI provider error: {0}")]
    Ai(String),
}
