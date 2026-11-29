use std::path::PathBuf;

use serde::Serialize;
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Error, Serialize)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum PathSafetyViolation {
    #[error("path is empty")]
    Empty,
    #[error("path must be an absolute Windows drive or UNC path")]
    NotAbsolute,
    #[error("path contains an unsupported Windows namespace prefix")]
    UnsupportedPrefix,
    #[error("path traversal '..' escapes above root")]
    TraversalAboveRoot,
    #[error("cannot target the root of a drive or network share")]
    DriveRoot,
    #[error("cannot operate on files directly in the root of a drive")]
    FileInDriveRoot,
    #[error("cannot operate inside protected Windows directory")]
    WindowsDirectory,
    #[error("cannot operate inside Program Files")]
    ProgramFiles,
    #[error("cannot operate inside Program Files (x86)")]
    ProgramFilesX86,
    #[error("cannot operate inside AppData")]
    AppData,
    #[error("cannot operate inside ProgramData")]
    ProgramData,
    #[error("cannot operate inside $Recycle.Bin")]
    RecycleBin,
    #[error("filename '{name}' is a reserved Windows device name")]
    ReservedWindowsName { name: String },
    #[error("filename '{name}' contains invalid Windows characters or trailing dot/space")]
    InvalidWindowsFilename { name: String },
}

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("unsupported schema_version {found}, expected {expected}")]
    UnsupportedSchemaVersion { expected: u32, found: u32 },

    #[error("invalid rules JSON: {0}")]
    InvalidConfigJson(#[from] serde_json::Error),

    #[error("watched folder id cannot be empty")]
    EmptyFolderId,

    #[error("duplicate watched folder id '{0}'")]
    DuplicateFolderId(String),

    #[error("watched folder name cannot be empty for folder '{0}'")]
    EmptyFolderName(String),

    #[error("unsafe watched folder path '{path}': {reason}")]
    UnsafeWatchedFolderPath {
        folder_id: String,
        path: PathBuf,
        reason: PathSafetyViolation,
    },

    #[error("rule id cannot be empty")]
    EmptyRuleId,

    #[error("duplicate rule id '{0}'")]
    DuplicateRuleId(String),

    #[error("rule name cannot be empty for rule '{0}'")]
    EmptyRuleName(String),

    #[error("rule '{rule_id}' references unknown watched folder '{folder_id}'")]
    UnknownFolderReference { rule_id: String, folder_id: String },

    #[error("rule '{rule_id}' has an invalid extension condition: {reason}")]
    InvalidExtensionCondition { rule_id: String, reason: String },

    #[error("rule '{rule_id}' has an empty text condition value")]
    EmptyTextCondition { rule_id: String },

    #[error("rule '{rule_id}' has an invalid glob pattern '{pattern}': {reason}")]
    InvalidGlobPattern {
        rule_id: String,
        pattern: String,
        reason: String,
    },

    #[error("rule '{rule_id}' has an invalid regex pattern '{pattern}': {reason}")]
    InvalidRegexPattern {
        rule_id: String,
        pattern: String,
        reason: String,
    },

    #[error("rule '{rule_id}' has an overflowing size condition")]
    SizeOverflow { rule_id: String },

    #[error("rule '{rule_id}' has an unsafe destination path '{path}': {reason}")]
    UnsafeDestinationPath {
        rule_id: String,
        path: PathBuf,
        reason: PathSafetyViolation,
    },

    #[error("rule '{rule_id}' has an invalid template '{template}': {reason}")]
    InvalidTemplate {
        rule_id: String,
        template: String,
        reason: String,
    },

    #[error("invalid exclusion in {context} ('{pattern}'): {reason}")]
    InvalidExclusion {
        context: String,
        pattern: String,
        reason: String,
    },

    #[error("invalid organization setting: {reason}")]
    InvalidOrganizationConfig { reason: String },

    #[error("invalid AI configuration: {reason}")]
    InvalidAiConfig { reason: String },

    #[error("destination path '{path}' has no valid parent directory")]
    MissingParentDirectory { path: PathBuf },

    #[error("destination path '{path}' has no valid filename")]
    MissingFilename { path: PathBuf },

    #[error("could not resolve a unique collision-free filename near '{path}' after {attempts} attempts")]
    CollisionLimitExceeded { path: PathBuf, attempts: u32 },

    #[error("rule cycle detected: {}", cycle.join(" -> "))]
    RuleCycleDetected { cycle: Vec<String> },
}
