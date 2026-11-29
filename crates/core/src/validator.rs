use std::collections::HashSet;

use crate::cycle::detect_rule_cycles;
use crate::error::CoreError;
use crate::evaluator::CompiledRule;
use crate::exclusions::validate_exclusion_entry;
use crate::models::{
    AiPipelineMode, AiProviderConfig, AiProviderKind, Rule, RulesConfig, CURRENT_SCHEMA_VERSION,
    MAX_AI_FILES_PER_BATCH, MIN_SUPPORTED_SCHEMA_VERSION,
};
use crate::safety::{validate_directory_safety, validate_windows_filename_str};

pub fn validate_config(config: &RulesConfig) -> Result<(), CoreError> {
    if config.schema_version != CURRENT_SCHEMA_VERSION {
        return Err(CoreError::UnsupportedSchemaVersion {
            expected: CURRENT_SCHEMA_VERSION,
            found: config.schema_version,
        });
    }

    if !(50..=30_000).contains(&config.debounce_ms) {
        return Err(CoreError::InvalidOrganizationConfig {
            reason: "debounce_ms must be between 50 and 30000 ms".to_owned(),
        });
    }
    if !(1..=512).contains(&config.organization.max_content_scan_mb) {
        return Err(CoreError::InvalidOrganizationConfig {
            reason: "max_content_scan_mb must be between 1 and 512 MB".to_owned(),
        });
    }
    if !(2..=100).contains(&config.organization.min_topic_group_size) {
        return Err(CoreError::InvalidOrganizationConfig {
            reason: "min_topic_group_size must be between 2 and 100".to_owned(),
        });
    }

    validate_ai_settings(&config.ai)?;

    let mut category_ids = HashSet::with_capacity(config.organization.categories.len());
    for category in &config.organization.categories {
        if category.id.trim().is_empty() {
            return Err(CoreError::InvalidOrganizationConfig {
                reason: "category id cannot be empty".to_owned(),
            });
        }
        if !category_ids.insert(category.id.clone()) {
            return Err(CoreError::InvalidOrganizationConfig {
                reason: format!("duplicate category id '{}'", category.id),
            });
        }
        if category.name.trim().is_empty() {
            return Err(CoreError::InvalidOrganizationConfig {
                reason: format!("category name cannot be empty for '{}'", category.id),
            });
        }
        validate_windows_filename_str(&category.folder_name).map_err(|reason| {
            CoreError::InvalidOrganizationConfig {
                reason: format!(
                    "category '{}' has invalid Windows folder_name '{}': {reason}",
                    category.id, category.folder_name
                ),
            }
        })?;
    }

    let mut global_excl_ids = HashSet::with_capacity(config.global_exclusions.len());
    for exclusion in &config.global_exclusions {
        if !global_excl_ids.insert(exclusion.id.clone()) {
            return Err(CoreError::InvalidExclusion {
                context: "global_exclusions".to_owned(),
                pattern: exclusion.pattern.clone(),
                reason: format!("duplicate exclusion id '{}'", exclusion.id),
            });
        }
        validate_exclusion_entry("global_exclusions", None, exclusion)?;
    }

    let mut folder_ids = HashSet::with_capacity(config.watched_folders.len());
    for folder in &config.watched_folders {
        if folder.id.trim().is_empty() {
            return Err(CoreError::EmptyFolderId);
        }
        if !folder_ids.insert(folder.id.clone()) {
            return Err(CoreError::DuplicateFolderId(folder.id.clone()));
        }
        if folder.name.trim().is_empty() {
            return Err(CoreError::EmptyFolderName(folder.id.clone()));
        }
        validate_directory_safety(&folder.path).map_err(|reason| {
            CoreError::UnsafeWatchedFolderPath {
                folder_id: folder.id.clone(),
                path: folder.path.clone(),
                reason,
            }
        })?;

        let mut excl_ids = HashSet::with_capacity(folder.exclusions.len());
        let context = format!("folder '{}'", folder.id);
        for exclusion in &folder.exclusions {
            if !excl_ids.insert(exclusion.id.clone()) {
                return Err(CoreError::InvalidExclusion {
                    context: context.clone(),
                    pattern: exclusion.pattern.clone(),
                    reason: format!("duplicate exclusion id '{}'", exclusion.id),
                });
            }
            validate_exclusion_entry(&context, Some(&folder.path), exclusion)?;
        }

        if let Some(ref ov) = folder.organization_override {
            if let Some(min_size) = ov.min_topic_group_size {
                if !(2..=100).contains(&min_size) {
                    return Err(CoreError::InvalidOrganizationConfig {
                        reason: format!(
                            "folder '{}' min_topic_group_size must be between 2 and 100",
                            folder.id
                        ),
                    });
                }
            }
        }
    }

    let mut rule_ids = HashSet::with_capacity(config.rules.len());
    for rule in &config.rules {
        if rule.id.trim().is_empty() {
            return Err(CoreError::EmptyRuleId);
        }
        if !rule_ids.insert(rule.id.clone()) {
            return Err(CoreError::DuplicateRuleId(rule.id.clone()));
        }
        if rule.name.trim().is_empty() {
            return Err(CoreError::EmptyRuleName(rule.id.clone()));
        }
        for folder_id in &rule.folder_ids {
            if !folder_ids.contains(folder_id) {
                return Err(CoreError::UnknownFolderReference {
                    rule_id: rule.id.clone(),
                    folder_id: folder_id.clone(),
                });
            }
        }
        CompiledRule::compile(rule)?;
    }

    detect_rule_cycles(config)?;
    Ok(())
}

fn validate_ai_settings(ai: &crate::models::AiSettings) -> Result<(), CoreError> {
    if !(200..=16_000).contains(&ai.max_chars_per_file) {
        return Err(CoreError::InvalidAiConfig {
            reason: "max_chars_per_file must be between 200 and 16000".to_owned(),
        });
    }
    if !(1..=MAX_AI_FILES_PER_BATCH).contains(&ai.max_files_per_batch) {
        return Err(CoreError::InvalidAiConfig {
            reason: format!("max_files_per_batch must be between 1 and {MAX_AI_FILES_PER_BATCH}"),
        });
    }
    if !(5..=180).contains(&ai.timeout_secs) {
        return Err(CoreError::InvalidAiConfig {
            reason: "timeout_secs must be between 5 and 180".to_owned(),
        });
    }

    validate_ai_provider("primary_provider", &ai.primary_provider, ai.enabled)?;
    if let Some(ref secondary) = ai.secondary_provider {
        validate_ai_provider(
            "secondary_provider",
            secondary,
            ai.enabled && matches!(ai.pipeline_mode, AiPipelineMode::DualStage),
        )?;
    }

    Ok(())
}

fn validate_ai_provider(
    slot_label: &str,
    provider: &AiProviderConfig,
    strict: bool,
) -> Result<(), CoreError> {
    if strict && provider.model.trim().is_empty() {
        return Err(CoreError::InvalidAiConfig {
            reason: format!("{slot_label} model cannot be empty"),
        });
    }
    let trimmed_url = provider.base_url.trim();
    if matches!(provider.provider_kind, AiProviderKind::OpenAiCompatible)
        && strict
        && trimmed_url.is_empty()
    {
        return Err(CoreError::InvalidAiConfig {
            reason: format!("{slot_label} base_url is required for openai_compatible"),
        });
    }
    if !trimmed_url.is_empty()
        && !trimmed_url.starts_with("http://")
        && !trimmed_url.starts_with("https://")
    {
        return Err(CoreError::InvalidAiConfig {
            reason: format!("{slot_label} base_url must start with http:// or https://"),
        });
    }
    Ok(())
}

pub fn validate_rule_save(config: &RulesConfig, candidate: Rule) -> Result<RulesConfig, CoreError> {
    let mut updated = config.clone();
    if let Some(existing) = updated.rules.iter_mut().find(|r| r.id == candidate.id) {
        *existing = candidate;
    } else {
        updated.rules.push(candidate);
    }
    validate_config(&updated)?;
    Ok(updated)
}

pub fn import_rules_json(json: &str) -> Result<RulesConfig, CoreError> {
    let mut config: RulesConfig = serde_json::from_str(json)?;
    if config.schema_version >= MIN_SUPPORTED_SCHEMA_VERSION
        && config.schema_version < CURRENT_SCHEMA_VERSION
    {
        config.schema_version = CURRENT_SCHEMA_VERSION;
    }
    validate_config(&config)?;
    Ok(config)
}

pub fn export_rules_json(config: &RulesConfig) -> Result<String, CoreError> {
    validate_config(config)?;
    Ok(serde_json::to_string_pretty(config)?)
}
