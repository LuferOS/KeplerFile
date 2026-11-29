use std::collections::HashSet;

use crate::cycle::detect_rule_cycles;
use crate::error::CoreError;
use crate::evaluator::CompiledRule;
use crate::models::{Rule, RulesConfig, CURRENT_SCHEMA_VERSION};
use crate::safety::validate_directory_safety;

pub fn validate_config(config: &RulesConfig) -> Result<(), CoreError> {
    if config.schema_version != CURRENT_SCHEMA_VERSION {
        return Err(CoreError::UnsupportedSchemaVersion {
            expected: CURRENT_SCHEMA_VERSION,
            found: config.schema_version,
        });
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
    let config: RulesConfig = serde_json::from_str(json)?;
    validate_config(&config)?;
    Ok(config)
}

pub fn export_rules_json(config: &RulesConfig) -> Result<String, CoreError> {
    validate_config(config)?;
    Ok(serde_json::to_string_pretty(config)?)
}
