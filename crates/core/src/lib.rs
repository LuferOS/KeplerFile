#![deny(clippy::unwrap_used)]
#![deny(clippy::expect_used)]

pub mod collision;
pub mod cycle;
pub mod error;
pub mod evaluator;
pub mod models;
pub mod planner;
pub mod safety;
pub mod template;
pub mod validator;

pub use collision::resolve_collision;
pub use cycle::detect_rule_cycles;
pub use error::{CoreError, PathSafetyViolation};
pub use evaluator::{evaluate_rule, CompiledRule, CompiledRuleset};
pub use models::{
    ComparisonOperator, Condition, DryRunReport, EvaluationContext, FileSnapshot, MatchMode,
    PlannedAction, PlannedActionKind, Rule, RuleAction, RulesConfig, SimulationOptions, SizeUnit,
    SkipReason, SkippedFile, TextOperator, WatchedFolder, CURRENT_SCHEMA_VERSION,
};
pub use planner::{plan_folder_run, plan_folder_with_compiled};
pub use safety::{
    is_ignored_temp_extension, validate_directory_safety, validate_file_safety,
    validate_windows_filename_os, validate_windows_filename_str, NormalizedWindowsPath,
    IGNORED_TEMP_EXTENSIONS,
};
pub use template::{
    analyze_destination_template, civil_date_from_unix, render_destination_dir, render_filename,
    CompiledTemplate, DateParts, DestinationTemplatePlan,
};
pub use validator::{export_rules_json, import_rules_json, validate_config, validate_rule_save};
