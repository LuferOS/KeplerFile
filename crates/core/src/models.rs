use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize, Serializer};

fn serialize_path_lossy<S>(path: &Path, serializer: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    serializer.serialize_str(&path.to_string_lossy())
}

fn serialize_opt_path_lossy<S>(path: &Option<PathBuf>, serializer: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    match path {
        Some(p) => serializer.serialize_some(&p.to_string_lossy()),
        None => serializer.serialize_none(),
    }
}

pub const CURRENT_SCHEMA_VERSION: u32 = 1;

fn default_schema_version() -> u32 {
    CURRENT_SCHEMA_VERSION
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RulesConfig {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub global_paused: bool,
    #[serde(default)]
    pub watched_folders: Vec<WatchedFolder>,
    #[serde(default)]
    pub rules: Vec<Rule>,
}

impl Default for RulesConfig {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            global_paused: false,
            watched_folders: Vec::new(),
            rules: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WatchedFolder {
    pub id: String,
    pub name: String,
    pub path: PathBuf,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub recursive: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub id: String,
    pub name: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub folder_ids: Vec<String>,
    #[serde(default)]
    pub priority: u32,
    pub match_mode: MatchMode,
    #[serde(default)]
    pub conditions: Vec<Condition>,
    pub action: RuleAction,
    #[serde(default = "default_true")]
    pub stop_on_match: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MatchMode {
    #[serde(rename = "AND", alias = "and", alias = "all", alias = "All")]
    And,
    #[serde(rename = "OR", alias = "or", alias = "any", alias = "Any")]
    Or,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextOperator {
    Contains,
    StartsWith,
    EndsWith,
    Equals,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ComparisonOperator {
    GreaterThan,
    GreaterOrEqual,
    LessThan,
    LessOrEqual,
    Equal,
}

impl ComparisonOperator {
    pub fn matches_u64(self, actual: u64, threshold: u64) -> bool {
        match self {
            Self::GreaterThan => actual > threshold,
            Self::GreaterOrEqual => actual >= threshold,
            Self::LessThan => actual < threshold,
            Self::LessOrEqual => actual <= threshold,
            Self::Equal => actual == threshold,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SizeUnit {
    Bytes,
    Kilobytes,
    Megabytes,
    Gigabytes,
}

impl SizeUnit {
    pub fn multiplier(self) -> u64 {
        match self {
            Self::Bytes => 1,
            Self::Kilobytes => 1_024,
            Self::Megabytes => 1_048_576,
            Self::Gigabytes => 1_073_741_824,
        }
    }

    pub fn to_bytes(self, value: u64) -> Option<u64> {
        value.checked_mul(self.multiplier())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Condition {
    Extension {
        values: Vec<String>,
        #[serde(default)]
        negate: bool,
    },
    NameText {
        operator: TextOperator,
        value: String,
        #[serde(default)]
        case_sensitive: bool,
        #[serde(default)]
        negate: bool,
    },
    Glob {
        pattern: String,
        #[serde(default)]
        case_sensitive: bool,
        #[serde(default)]
        negate: bool,
    },
    Regex {
        pattern: String,
        #[serde(default)]
        case_sensitive: bool,
        #[serde(default)]
        negate: bool,
    },
    Size {
        operator: ComparisonOperator,
        value: u64,
        unit: SizeUnit,
    },
    AgeDays {
        operator: ComparisonOperator,
        days: u64,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RuleAction {
    Move {
        destination_dir: PathBuf,
        #[serde(default)]
        rename_template: Option<String>,
    },
    Copy {
        destination_dir: PathBuf,
        #[serde(default)]
        rename_template: Option<String>,
    },
    Rename {
        template: String,
    },
    Trash,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileSnapshot {
    pub path: PathBuf,
    pub file_name: OsString,
    pub relative_path: Option<PathBuf>,
    pub size_bytes: u64,
    pub modified_unix_secs: i64,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub is_reparse_point: bool,
}

impl FileSnapshot {
    pub fn from_path(path: PathBuf, size_bytes: u64, modified_unix_secs: i64) -> Self {
        let file_name = path
            .file_name()
            .map(OsStr::to_os_string)
            .unwrap_or_default();
        Self {
            path,
            file_name,
            relative_path: None,
            size_bytes,
            modified_unix_secs,
            is_dir: false,
            is_symlink: false,
            is_reparse_point: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EvaluationContext {
    pub now_unix_secs: i64,
    pub utc_offset_secs: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SimulationOptions {
    pub respect_global_pause: bool,
    pub respect_folder_enabled: bool,
}

impl SimulationOptions {
    pub fn live() -> Self {
        Self {
            respect_global_pause: true,
            respect_folder_enabled: true,
        }
    }

    pub fn dry_run() -> Self {
        Self {
            respect_global_pause: false,
            respect_folder_enabled: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlannedActionKind {
    Move,
    Copy,
    Rename,
    Trash,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlannedAction {
    pub rule_id: String,
    pub rule_name: String,
    pub action_kind: PlannedActionKind,
    #[serde(serialize_with = "serialize_path_lossy")]
    pub source_path: PathBuf,
    #[serde(serialize_with = "serialize_opt_path_lossy")]
    pub destination_path: Option<PathBuf>,
    #[serde(serialize_with = "serialize_opt_path_lossy")]
    pub intended_destination_path: Option<PathBuf>,
    pub collision_resolved: bool,
    pub file_size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "reason", rename_all = "snake_case")]
pub enum SkipReason {
    Paused,
    FolderDisabled,
    Directory,
    SymlinkOrReparsePoint,
    TempDownloadExtension,
    ProtectedSourcePath { detail: String },
    BlockedDestination { detail: String },
    InvalidTemplateRender { detail: String },
    NoMatchingRule,
    DestinationUnchanged,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkippedFile {
    #[serde(serialize_with = "serialize_path_lossy")]
    pub path: PathBuf,
    pub reason: SkipReason,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DryRunReport {
    pub folder_id: String,
    #[serde(serialize_with = "serialize_path_lossy")]
    pub folder_path: PathBuf,
    pub scanned_files: usize,
    pub planned_actions: Vec<PlannedAction>,
    pub skipped_files: Vec<SkippedFile>,
}
