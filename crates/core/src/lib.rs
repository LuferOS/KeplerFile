#![deny(clippy::unwrap_used)]
#![deny(clippy::expect_used)]

pub mod ai_plan;
pub mod collision;
pub mod cycle;
pub mod error;
pub mod evaluator;
pub mod exclusions;
pub mod models;
pub mod planner;
pub mod safety;
pub mod smart;
pub mod template;
pub mod validator;

pub use ai_plan::{
    format_ai_reason_label, sanitize_ai_filename, sanitize_ai_relative_subpath, AiAnalystSummary,
    AiProposalItem,
};
pub use collision::resolve_collision;
pub use cycle::detect_rule_cycles;
pub use error::{CoreError, PathSafetyViolation};
pub use evaluator::{evaluate_rule, CompiledRule, CompiledRuleset};
pub use exclusions::{validate_exclusion_entry, ExclusionMatcher};
pub use models::{
    default_categories, AiPipelineMode, AiProviderConfig, AiProviderKind, AiSettings, AiSlot,
    CategoryDefinition, CombinedPipeline, ComparisonOperator, Condition, DateCriterion,
    DateFormatOption, DryRunReport, EvaluationContext, ExclusionEntry, ExclusionKind, FileSnapshot,
    FolderOrganizationOverride, MatchMode, OrganizationMode, OrganizationSettings, PlannedAction,
    PlannedActionKind, Rule, RuleAction, RulesConfig, SimulationOptions, SizeUnit, SkipReason,
    SkippedFile, TextOperator, TopicFallbackStrategy, WatchedFolder, CURRENT_SCHEMA_VERSION,
    DEFAULT_AI_MAX_CHARS_PER_FILE, DEFAULT_AI_MAX_FILES_PER_BATCH, DEFAULT_AI_TIMEOUT_SECS,
    DEFAULT_DEBOUNCE_MS, DEFAULT_MAX_CONTENT_SCAN_MB, DEFAULT_MIN_TOPIC_GROUP_SIZE,
    MAX_AI_FILES_PER_BATCH, MIN_SUPPORTED_SCHEMA_VERSION,
};
pub use planner::{
    plan_folder_run, plan_folder_with_ai_proposals, plan_folder_with_compiled, select_files_for_ai,
};
pub use safety::{
    is_ignored_temp_extension, validate_directory_safety, validate_file_safety,
    validate_windows_filename_os, validate_windows_filename_str, NormalizedWindowsPath,
    IGNORED_TEMP_EXTENSIONS,
};
pub use smart::{
    build_smart_plan, classify_by_category, sanitize_folder_segment, EffectiveOrganization,
    SmartDecision,
};
pub use template::{
    analyze_destination_template, civil_date_from_unix, render_destination_dir, render_filename,
    CompiledTemplate, DateParts, DestinationTemplatePlan,
};
pub use validator::{export_rules_json, import_rules_json, validate_config, validate_rule_save};
