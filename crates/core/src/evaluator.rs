use std::ffi::OsStr;
use std::path::Path;

use globset::{GlobBuilder, GlobMatcher};
use regex::{Regex, RegexBuilder};

use crate::error::CoreError;
use crate::models::{
    ComparisonOperator, Condition, EvaluationContext, FileSnapshot, MatchMode, Rule, RuleAction,
    RulesConfig, TextOperator,
};
use crate::safety::{is_ignored_temp_extension, validate_file_safety};
use crate::template::{analyze_destination_template, CompiledTemplate, DestinationTemplatePlan};

#[derive(Debug, Clone)]
pub enum CompiledCondition {
    Extension {
        values: Vec<String>,
        negate: bool,
    },
    NameText {
        operator: TextOperator,
        value: String,
        case_sensitive: bool,
        negate: bool,
    },
    Glob {
        matcher: GlobMatcher,
        match_relative: bool,
        negate: bool,
    },
    Regex {
        regex: Regex,
        negate: bool,
    },
    Size {
        operator: ComparisonOperator,
        threshold_bytes: u64,
    },
    AgeDays {
        operator: ComparisonOperator,
        days: u64,
    },
}

#[derive(Debug, Clone)]
pub enum CompiledAction {
    Move {
        dest_plan: DestinationTemplatePlan,
        rename_template: Option<CompiledTemplate>,
    },
    Copy {
        dest_plan: DestinationTemplatePlan,
        rename_template: Option<CompiledTemplate>,
    },
    Rename {
        template: CompiledTemplate,
    },
    Trash,
}

#[derive(Debug, Clone)]
pub struct CompiledRule {
    pub rule: Rule,
    pub conditions: Vec<CompiledCondition>,
    pub action: CompiledAction,
}

#[derive(Debug, Clone)]
pub struct CompiledRuleset {
    pub rules: Vec<CompiledRule>,
}

impl CompiledCondition {
    pub fn compile(rule_id: &str, condition: &Condition) -> Result<Self, CoreError> {
        match condition {
            Condition::Extension { values, negate } => {
                if values.is_empty() {
                    return Err(CoreError::InvalidExtensionCondition {
                        rule_id: rule_id.to_owned(),
                        reason: "extension list cannot be empty".to_owned(),
                    });
                }
                let mut normalized = Vec::with_capacity(values.len());
                for raw in values {
                    let trimmed = raw.trim().trim_start_matches('.').to_lowercase();
                    if trimmed.is_empty() {
                        return Err(CoreError::InvalidExtensionCondition {
                            rule_id: rule_id.to_owned(),
                            reason: "extension entry cannot be empty".to_owned(),
                        });
                    }
                    normalized.push(trimmed);
                }
                Ok(Self::Extension {
                    values: normalized,
                    negate: *negate,
                })
            }
            Condition::NameText {
                operator,
                value,
                case_sensitive,
                negate,
            } => {
                if value.is_empty() {
                    return Err(CoreError::EmptyTextCondition {
                        rule_id: rule_id.to_owned(),
                    });
                }
                let prepared = if *case_sensitive {
                    value.clone()
                } else {
                    value.to_lowercase()
                };
                Ok(Self::NameText {
                    operator: *operator,
                    value: prepared,
                    case_sensitive: *case_sensitive,
                    negate: *negate,
                })
            }
            Condition::Glob {
                pattern,
                case_sensitive,
                negate,
            } => {
                if pattern.trim().is_empty() {
                    return Err(CoreError::InvalidGlobPattern {
                        rule_id: rule_id.to_owned(),
                        pattern: pattern.clone(),
                        reason: "glob pattern cannot be empty".to_owned(),
                    });
                }
                let normalized_pattern = pattern.replace('\\', "/");
                let match_relative = normalized_pattern.contains('/');
                let glob = GlobBuilder::new(&normalized_pattern)
                    .case_insensitive(!*case_sensitive)
                    .build()
                    .map_err(|err| CoreError::InvalidGlobPattern {
                        rule_id: rule_id.to_owned(),
                        pattern: pattern.clone(),
                        reason: err.to_string(),
                    })?;
                Ok(Self::Glob {
                    matcher: glob.compile_matcher(),
                    match_relative,
                    negate: *negate,
                })
            }
            Condition::Regex {
                pattern,
                case_sensitive,
                negate,
            } => {
                if pattern.is_empty() {
                    return Err(CoreError::InvalidRegexPattern {
                        rule_id: rule_id.to_owned(),
                        pattern: pattern.clone(),
                        reason: "regex pattern cannot be empty".to_owned(),
                    });
                }
                let regex = RegexBuilder::new(pattern)
                    .case_insensitive(!*case_sensitive)
                    .build()
                    .map_err(|err| CoreError::InvalidRegexPattern {
                        rule_id: rule_id.to_owned(),
                        pattern: pattern.clone(),
                        reason: err.to_string(),
                    })?;
                Ok(Self::Regex {
                    regex,
                    negate: *negate,
                })
            }
            Condition::Size {
                operator,
                value,
                unit,
            } => {
                let threshold_bytes =
                    unit.to_bytes(*value)
                        .ok_or_else(|| CoreError::SizeOverflow {
                            rule_id: rule_id.to_owned(),
                        })?;
                Ok(Self::Size {
                    operator: *operator,
                    threshold_bytes,
                })
            }
            Condition::AgeDays { operator, days } => Ok(Self::AgeDays {
                operator: *operator,
                days: *days,
            }),
        }
    }

    pub fn matches(&self, file: &FileSnapshot, context: EvaluationContext) -> bool {
        match self {
            Self::Extension { values, negate } => {
                let matched = match_extension(&file.path, &file.file_name, values);
                matched ^ *negate
            }
            Self::NameText {
                operator,
                value,
                case_sensitive,
                negate,
            } => {
                let raw_name = file.file_name.to_string_lossy();
                let candidate = if *case_sensitive {
                    raw_name.into_owned()
                } else {
                    raw_name.to_lowercase()
                };
                let matched = match operator {
                    TextOperator::Contains => candidate.contains(value.as_str()),
                    TextOperator::StartsWith => candidate.starts_with(value.as_str()),
                    TextOperator::EndsWith => candidate.ends_with(value.as_str()),
                    TextOperator::Equals => candidate == *value,
                };
                matched ^ *negate
            }
            Self::Glob {
                matcher,
                match_relative,
                negate,
            } => {
                let matched = if *match_relative {
                    let target = file.relative_path.as_deref().unwrap_or(file.path.as_path());
                    let normalized = target.to_string_lossy().replace('\\', "/");
                    matcher.is_match(normalized)
                } else {
                    matcher.is_match(Path::new(&file.file_name))
                };
                matched ^ *negate
            }
            Self::Regex { regex, negate } => {
                let candidate = file.file_name.to_string_lossy();
                let matched = regex.is_match(&candidate);
                matched ^ *negate
            }
            Self::Size {
                operator,
                threshold_bytes,
            } => operator.matches_u64(file.size_bytes, *threshold_bytes),
            Self::AgeDays { operator, days } => {
                let elapsed = context
                    .now_unix_secs
                    .saturating_sub(file.modified_unix_secs)
                    .max(0) as u64;
                let age_days = elapsed / 86_400;
                operator.matches_u64(age_days, *days)
            }
        }
    }
}

impl CompiledAction {
    pub fn compile(rule_id: &str, action: &RuleAction) -> Result<Self, CoreError> {
        match action {
            RuleAction::Move {
                destination_dir,
                rename_template,
            } => {
                let dest_plan = analyze_destination_template(rule_id, destination_dir)?;
                let compiled_rename = match rename_template {
                    Some(tpl) => Some(CompiledTemplate::parse_filename(rule_id, tpl)?),
                    None => None,
                };
                Ok(Self::Move {
                    dest_plan,
                    rename_template: compiled_rename,
                })
            }
            RuleAction::Copy {
                destination_dir,
                rename_template,
            } => {
                let dest_plan = analyze_destination_template(rule_id, destination_dir)?;
                let compiled_rename = match rename_template {
                    Some(tpl) => Some(CompiledTemplate::parse_filename(rule_id, tpl)?),
                    None => None,
                };
                Ok(Self::Copy {
                    dest_plan,
                    rename_template: compiled_rename,
                })
            }
            RuleAction::Rename { template } => Ok(Self::Rename {
                template: CompiledTemplate::parse_filename(rule_id, template)?,
            }),
            RuleAction::Trash => Ok(Self::Trash),
        }
    }
}

impl CompiledRule {
    pub fn compile(rule: &Rule) -> Result<Self, CoreError> {
        let mut conditions = Vec::with_capacity(rule.conditions.len());
        for condition in &rule.conditions {
            conditions.push(CompiledCondition::compile(&rule.id, condition)?);
        }
        let action = CompiledAction::compile(&rule.id, &rule.action)?;
        Ok(Self {
            rule: rule.clone(),
            conditions,
            action,
        })
    }

    pub fn applies_to_folder(&self, folder_id: &str) -> bool {
        self.rule.folder_ids.is_empty() || self.rule.folder_ids.iter().any(|id| id == folder_id)
    }

    pub fn matches_file(&self, file: &FileSnapshot, context: EvaluationContext) -> bool {
        if !self.rule.enabled || self.conditions.is_empty() {
            return false;
        }
        if file.is_dir
            || file.is_symlink
            || file.is_reparse_point
            || is_ignored_temp_extension(&file.path)
            || validate_file_safety(&file.path).is_err()
        {
            return false;
        }
        match self.rule.match_mode {
            MatchMode::And => self
                .conditions
                .iter()
                .all(|condition| condition.matches(file, context)),
            MatchMode::Or => self
                .conditions
                .iter()
                .any(|condition| condition.matches(file, context)),
        }
    }
}

impl CompiledRuleset {
    pub fn compile(config: &RulesConfig) -> Result<Self, CoreError> {
        let mut indexed: Vec<(usize, CompiledRule)> = Vec::with_capacity(config.rules.len());
        for (idx, rule) in config.rules.iter().enumerate() {
            indexed.push((idx, CompiledRule::compile(rule)?));
        }
        indexed.sort_by_key(|(idx, compiled)| (compiled.rule.priority, *idx));
        let rules = indexed.into_iter().map(|(_, compiled)| compiled).collect();
        Ok(Self { rules })
    }
}

pub fn evaluate_rule(
    rule: &Rule,
    file: &FileSnapshot,
    context: EvaluationContext,
) -> Result<bool, CoreError> {
    let compiled = CompiledRule::compile(rule)?;
    Ok(compiled.matches_file(file, context))
}

fn match_extension(path: &Path, file_name: &OsStr, expected: &[String]) -> bool {
    let single_ext = path
        .extension()
        .map(|ext| ext.to_string_lossy().to_lowercase());
    let full_name_lower = file_name.to_string_lossy().to_lowercase();

    expected.iter().any(|candidate| {
        if candidate.contains('.') {
            full_name_lower.len() > candidate.len() + 1
                && full_name_lower.ends_with(candidate.as_str())
                && full_name_lower.as_bytes()[full_name_lower.len() - candidate.len() - 1] == b'.'
        } else {
            single_ext.as_deref() == Some(candidate.as_str())
        }
    })
}
