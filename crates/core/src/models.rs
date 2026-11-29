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

pub const CURRENT_SCHEMA_VERSION: u32 = 3;
pub const MIN_SUPPORTED_SCHEMA_VERSION: u32 = 1;
pub const DEFAULT_DEBOUNCE_MS: u64 = 400;
pub const DEFAULT_MAX_CONTENT_SCAN_MB: u32 = 15;
pub const DEFAULT_MIN_TOPIC_GROUP_SIZE: usize = 2;
pub const DEFAULT_AI_MAX_CHARS_PER_FILE: usize = 2_000;
pub const DEFAULT_AI_MAX_FILES_PER_BATCH: usize = 25;
pub const DEFAULT_AI_TIMEOUT_SECS: u64 = 45;
pub const MAX_AI_FILES_PER_BATCH: usize = 60;

fn default_schema_version() -> u32 {
    CURRENT_SCHEMA_VERSION
}

fn default_true() -> bool {
    true
}

fn default_debounce_ms() -> u64 {
    DEFAULT_DEBOUNCE_MS
}

fn default_max_content_scan_mb() -> u32 {
    DEFAULT_MAX_CONTENT_SCAN_MB
}

fn default_min_topic_group_size() -> usize {
    DEFAULT_MIN_TOPIC_GROUP_SIZE
}

fn default_ai_max_chars_per_file() -> usize {
    DEFAULT_AI_MAX_CHARS_PER_FILE
}

fn default_ai_max_files_per_batch() -> usize {
    DEFAULT_AI_MAX_FILES_PER_BATCH
}

fn default_ai_timeout_secs() -> u64 {
    DEFAULT_AI_TIMEOUT_SECS
}

fn default_gemini_base_url() -> String {
    "https://generativelanguage.googleapis.com".to_owned()
}

fn default_gemini_model() -> String {
    "gemini-2.5-flash".to_owned()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiProviderKind {
    #[default]
    Gemini,
    OpenAi,
    OpenAiCompatible,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiPipelineMode {
    #[default]
    SingleStage,
    DualStage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiSlot {
    Primary,
    Secondary,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AiProviderConfig {
    #[serde(default)]
    pub provider_kind: AiProviderKind,
    #[serde(default = "default_gemini_base_url")]
    pub base_url: String,
    #[serde(default = "default_gemini_model")]
    pub model: String,
    #[serde(default)]
    pub custom_instructions: String,
}

impl Default for AiProviderConfig {
    fn default() -> Self {
        Self {
            provider_kind: AiProviderKind::Gemini,
            base_url: default_gemini_base_url(),
            model: default_gemini_model(),
            custom_instructions: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AiSettings {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub pipeline_mode: AiPipelineMode,
    #[serde(default)]
    pub primary_provider: AiProviderConfig,
    #[serde(default)]
    pub secondary_provider: Option<AiProviderConfig>,
    #[serde(default)]
    pub send_document_content: bool,
    #[serde(default = "default_ai_max_chars_per_file")]
    pub max_chars_per_file: usize,
    #[serde(default = "default_ai_max_files_per_batch")]
    pub max_files_per_batch: usize,
    #[serde(default)]
    pub allow_auto_watcher_ai: bool,
    #[serde(default = "default_ai_timeout_secs")]
    pub timeout_secs: u64,
}

impl Default for AiSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            pipeline_mode: AiPipelineMode::SingleStage,
            primary_provider: AiProviderConfig::default(),
            secondary_provider: None,
            send_document_content: false,
            max_chars_per_file: DEFAULT_AI_MAX_CHARS_PER_FILE,
            max_files_per_batch: DEFAULT_AI_MAX_FILES_PER_BATCH,
            allow_auto_watcher_ai: false,
            timeout_secs: DEFAULT_AI_TIMEOUT_SECS,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExclusionKind {
    File,
    Directory,
    Glob,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExclusionEntry {
    pub id: String,
    pub kind: ExclusionKind,
    pub pattern: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrganizationMode {
    #[default]
    ManualRules,
    ByCategory,
    ByDate,
    ByTopicCluster,
    Combined,
    AiOrganized,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CombinedPipeline {
    #[default]
    ManualThenCategory,
    ManualThenDate,
    ManualThenTopic,
    CategoryThenDate,
    TopicThenDate,
    ManualThenCategoryDate,
    ManualThenTopicDate,
    ManualThenAi,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum DateFormatOption {
    #[serde(rename = "YYYY")]
    Year,
    #[default]
    #[serde(rename = "YYYY-MM")]
    YearMonth,
    #[serde(rename = "YYYY/MM")]
    YearSlashMonth,
    #[serde(rename = "YYYY/MM/DD")]
    YearSlashMonthSlashDay,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DateCriterion {
    #[default]
    Modified,
    Created,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TopicFallbackStrategy {
    #[default]
    LeaveUntouched,
    FallbackCategory,
    FallbackDate,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CategoryDefinition {
    pub id: String,
    pub name: String,
    pub folder_name: String,
    #[serde(default)]
    pub extensions: Vec<String>,
    #[serde(default)]
    pub keywords: Vec<String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

pub fn default_categories() -> Vec<CategoryDefinition> {
    vec![
        CategoryDefinition {
            id: "finanzas".to_owned(),
            name: "Finanzas y Facturas".to_owned(),
            folder_name: "Finanzas y Facturas".to_owned(),
            extensions: vec![
                "xlsx".to_owned(),
                "xls".to_owned(),
                "csv".to_owned(),
                "ofx".to_owned(),
                "qif".to_owned(),
            ],
            keywords: vec![
                "factura".to_owned(),
                "invoice".to_owned(),
                "recibo".to_owned(),
                "receipt".to_owned(),
                "presupuesto".to_owned(),
                "budget".to_owned(),
                "impuesto".to_owned(),
                "tax".to_owned(),
                "banco".to_owned(),
                "bank".to_owned(),
                "pago".to_owned(),
                "payment".to_owned(),
                "nomina".to_owned(),
                "payroll".to_owned(),
                "transferencia".to_owned(),
                "iva".to_owned(),
                "saldo".to_owned(),
            ],
            enabled: true,
        },
        CategoryDefinition {
            id: "estudio".to_owned(),
            name: "Estudio y Apuntes".to_owned(),
            folder_name: "Estudio y Apuntes".to_owned(),
            extensions: Vec::new(),
            keywords: vec![
                "apuntes".to_owned(),
                "resumen".to_owned(),
                "examen".to_owned(),
                "parcial".to_owned(),
                "clase".to_owned(),
                "lecture".to_owned(),
                "tesis".to_owned(),
                "thesis".to_owned(),
                "tarea".to_owned(),
                "homework".to_owned(),
                "universidad".to_owned(),
                "curso".to_owned(),
                "silabo".to_owned(),
                "syllabus".to_owned(),
                "bibliografia".to_owned(),
                "estudio".to_owned(),
            ],
            enabled: true,
        },
        CategoryDefinition {
            id: "trabajo_legal".to_owned(),
            name: "Trabajo y Legal".to_owned(),
            folder_name: "Trabajo y Legal".to_owned(),
            extensions: Vec::new(),
            keywords: vec![
                "contrato".to_owned(),
                "contract".to_owned(),
                "acuerdo".to_owned(),
                "nda".to_owned(),
                "legal".to_owned(),
                "clausula".to_owned(),
                "firma".to_owned(),
                "acta".to_owned(),
                "informe".to_owned(),
                "report".to_owned(),
                "proyecto".to_owned(),
                "reunion".to_owned(),
                "minuta".to_owned(),
                "cliente".to_owned(),
                "propuesta".to_owned(),
            ],
            enabled: true,
        },
        CategoryDefinition {
            id: "documentos".to_owned(),
            name: "Documentos".to_owned(),
            folder_name: "Documentos".to_owned(),
            extensions: vec![
                "pdf".to_owned(),
                "doc".to_owned(),
                "docx".to_owned(),
                "odt".to_owned(),
                "rtf".to_owned(),
                "txt".to_owned(),
                "md".to_owned(),
                "pptx".to_owned(),
                "ppt".to_owned(),
                "pages".to_owned(),
            ],
            keywords: Vec::new(),
            enabled: true,
        },
        CategoryDefinition {
            id: "imagenes".to_owned(),
            name: "Imágenes".to_owned(),
            folder_name: "Imágenes".to_owned(),
            extensions: vec![
                "jpg".to_owned(),
                "jpeg".to_owned(),
                "png".to_owned(),
                "gif".to_owned(),
                "webp".to_owned(),
                "svg".to_owned(),
                "bmp".to_owned(),
                "tiff".to_owned(),
                "heic".to_owned(),
                "raw".to_owned(),
                "ico".to_owned(),
                "psd".to_owned(),
            ],
            keywords: Vec::new(),
            enabled: true,
        },
        CategoryDefinition {
            id: "videos".to_owned(),
            name: "Videos".to_owned(),
            folder_name: "Videos".to_owned(),
            extensions: vec![
                "mp4".to_owned(),
                "mkv".to_owned(),
                "avi".to_owned(),
                "mov".to_owned(),
                "wmv".to_owned(),
                "flv".to_owned(),
                "webm".to_owned(),
                "m4v".to_owned(),
            ],
            keywords: Vec::new(),
            enabled: true,
        },
        CategoryDefinition {
            id: "audio".to_owned(),
            name: "Audio".to_owned(),
            folder_name: "Audio".to_owned(),
            extensions: vec![
                "mp3".to_owned(),
                "wav".to_owned(),
                "flac".to_owned(),
                "aac".to_owned(),
                "ogg".to_owned(),
                "m4a".to_owned(),
                "wma".to_owned(),
                "opus".to_owned(),
            ],
            keywords: Vec::new(),
            enabled: true,
        },
        CategoryDefinition {
            id: "comprimidos".to_owned(),
            name: "Comprimidos".to_owned(),
            folder_name: "Comprimidos".to_owned(),
            extensions: vec![
                "zip".to_owned(),
                "rar".to_owned(),
                "7z".to_owned(),
                "tar".to_owned(),
                "gz".to_owned(),
                "bz2".to_owned(),
                "xz".to_owned(),
                "zst".to_owned(),
            ],
            keywords: Vec::new(),
            enabled: true,
        },
        CategoryDefinition {
            id: "instaladores".to_owned(),
            name: "Instaladores".to_owned(),
            folder_name: "Instaladores".to_owned(),
            extensions: vec![
                "exe".to_owned(),
                "msi".to_owned(),
                "msix".to_owned(),
                "appx".to_owned(),
                "dmg".to_owned(),
                "deb".to_owned(),
                "rpm".to_owned(),
                "iso".to_owned(),
            ],
            keywords: Vec::new(),
            enabled: true,
        },
        CategoryDefinition {
            id: "codigo".to_owned(),
            name: "Código".to_owned(),
            folder_name: "Código".to_owned(),
            extensions: vec![
                "rs".to_owned(),
                "ts".to_owned(),
                "tsx".to_owned(),
                "js".to_owned(),
                "jsx".to_owned(),
                "py".to_owned(),
                "go".to_owned(),
                "java".to_owned(),
                "c".to_owned(),
                "cpp".to_owned(),
                "h".to_owned(),
                "cs".to_owned(),
                "html".to_owned(),
                "css".to_owned(),
                "sql".to_owned(),
                "toml".to_owned(),
                "yaml".to_owned(),
                "yml".to_owned(),
                "json".to_owned(),
                "xml".to_owned(),
                "sh".to_owned(),
                "ps1".to_owned(),
            ],
            keywords: Vec::new(),
            enabled: true,
        },
    ]
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OrganizationSettings {
    #[serde(default)]
    pub mode: OrganizationMode,
    #[serde(default)]
    pub combined_pipeline: CombinedPipeline,
    #[serde(default = "default_true")]
    pub enable_content_scan: bool,
    #[serde(default = "default_max_content_scan_mb")]
    pub max_content_scan_mb: u32,
    #[serde(default)]
    pub date_format: DateFormatOption,
    #[serde(default)]
    pub date_criterion: DateCriterion,
    #[serde(default = "default_min_topic_group_size")]
    pub min_topic_group_size: usize,
    #[serde(default)]
    pub topic_fallback: TopicFallbackStrategy,
    #[serde(default = "default_categories")]
    pub categories: Vec<CategoryDefinition>,
}

impl Default for OrganizationSettings {
    fn default() -> Self {
        Self {
            mode: OrganizationMode::ManualRules,
            combined_pipeline: CombinedPipeline::ManualThenCategory,
            enable_content_scan: true,
            max_content_scan_mb: DEFAULT_MAX_CONTENT_SCAN_MB,
            date_format: DateFormatOption::YearMonth,
            date_criterion: DateCriterion::Modified,
            min_topic_group_size: DEFAULT_MIN_TOPIC_GROUP_SIZE,
            topic_fallback: TopicFallbackStrategy::LeaveUntouched,
            categories: default_categories(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FolderOrganizationOverride {
    pub mode: OrganizationMode,
    #[serde(default)]
    pub combined_pipeline: Option<CombinedPipeline>,
    #[serde(default)]
    pub date_format: Option<DateFormatOption>,
    #[serde(default)]
    pub date_criterion: Option<DateCriterion>,
    #[serde(default)]
    pub min_topic_group_size: Option<usize>,
    #[serde(default)]
    pub topic_fallback: Option<TopicFallbackStrategy>,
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
    #[serde(default)]
    pub global_exclusions: Vec<ExclusionEntry>,
    #[serde(default)]
    pub organization: OrganizationSettings,
    #[serde(default)]
    pub ai: AiSettings,
    #[serde(default = "default_debounce_ms")]
    pub debounce_ms: u64,
    #[serde(default = "default_true")]
    pub confirm_before_apply: bool,
    #[serde(default)]
    pub ignored_update_version: Option<String>,
}

impl Default for RulesConfig {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            global_paused: false,
            watched_folders: Vec::new(),
            rules: Vec::new(),
            global_exclusions: Vec::new(),
            organization: OrganizationSettings::default(),
            ai: AiSettings::default(),
            debounce_ms: DEFAULT_DEBOUNCE_MS,
            confirm_before_apply: true,
            ignored_update_version: None,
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
    #[serde(default)]
    pub exclusions: Vec<ExclusionEntry>,
    #[serde(default)]
    pub organization_override: Option<FolderOrganizationOverride>,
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
    pub created_unix_secs: i64,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub is_reparse_point: bool,
    pub content_preview: Option<String>,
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
            created_unix_secs: modified_unix_secs,
            is_dir: false,
            is_symlink: false,
            is_reparse_point: false,
            content_preview: None,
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
    #[serde(default)]
    pub reason_label: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "reason", rename_all = "snake_case")]
pub enum SkipReason {
    Paused,
    FolderDisabled,
    Directory,
    SymlinkOrReparsePoint,
    TempDownloadExtension,
    Excluded { detail: String },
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
