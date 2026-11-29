use keplerfile_core::CoreError;
use keplerfile_engine::EngineError;
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct IpcError {
    pub code: String,
    pub message: String,
}

impl IpcError {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }
}

impl From<CoreError> for IpcError {
    fn from(err: CoreError) -> Self {
        let code = match &err {
            CoreError::UnsupportedSchemaVersion { .. } => "UNSUPPORTED_SCHEMA_VERSION",
            CoreError::InvalidConfigJson(_) => "INVALID_JSON",
            CoreError::UnsafeWatchedFolderPath { .. } | CoreError::UnsafeDestinationPath { .. } => {
                "PROTECTED_PATH"
            }
            CoreError::RuleCycleDetected { .. } => "RULE_CYCLE_DETECTED",
            CoreError::InvalidAiConfig { .. } => "INVALID_AI_CONFIG",
            _ => "VALIDATION_ERROR",
        };
        Self::new(code, err.to_string())
    }
}

impl From<EngineError> for IpcError {
    fn from(err: EngineError) -> Self {
        match err {
            EngineError::Core(core_err) => core_err.into(),
            EngineError::SecretStore(msg) => Self::new("SECRET_STORE_ERROR", msg),
            EngineError::Ai(msg) => Self::new("AI_PROVIDER_ERROR", msg),
            EngineError::Safety(safety_err) => Self::new("PROTECTED_PATH", safety_err.to_string()),
            EngineError::TrashRequiresManualRestore { .. } => {
                Self::new("TRASH_MANUAL_RESTORE", err.to_string())
            }
            EngineError::UndoSourceCollision { .. } => Self::new("UNDO_COLLISION", err.to_string()),
            EngineError::UndoDestinationMissing { .. } => {
                Self::new("UNDO_DESTINATION_MISSING", err.to_string())
            }
            EngineError::UndoSizeMismatch { .. } => {
                Self::new("UNDO_SIZE_MISMATCH", err.to_string())
            }
            EngineError::AlreadyUndone { .. } => Self::new("ALREADY_UNDONE", err.to_string()),
            EngineError::HistoryEntryNotFound { .. } | EngineError::BatchNotFound { .. } => {
                Self::new("HISTORY_NOT_FOUND", err.to_string())
            }
            EngineError::FileLockedAfterRetries { .. } => Self::new("FILE_LOCKED", err.to_string()),
            EngineError::Sqlite(_) => Self::new("DATABASE_ERROR", err.to_string()),
            EngineError::Trash { .. } => Self::new("TRASH_ERROR", err.to_string()),
            EngineError::Watcher(_) => Self::new("WATCHER_ERROR", err.to_string()),
            EngineError::Io { .. } => Self::new("IO_ERROR", err.to_string()),
            other => Self::new("ENGINE_ERROR", other.to_string()),
        }
    }
}

impl From<tauri::Error> for IpcError {
    fn from(err: tauri::Error) -> Self {
        Self::new("TAURI_ERROR", err.to_string())
    }
}
