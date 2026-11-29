use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::ai_plan::{
    format_ai_reason_label, sanitize_ai_filename, sanitize_ai_relative_subpath, AiProposalItem,
};
use crate::collision::resolve_collision;
use crate::error::CoreError;
use crate::evaluator::{CompiledAction, CompiledRule, CompiledRuleset};
use crate::exclusions::ExclusionMatcher;
use crate::models::{
    DryRunReport, EvaluationContext, FileSnapshot, PlannedAction, PlannedActionKind, RulesConfig,
    SimulationOptions, SkipReason, SkippedFile, WatchedFolder,
};
use crate::safety::{is_ignored_temp_extension, validate_file_safety, NormalizedWindowsPath};
use crate::smart::{build_smart_plan, EffectiveOrganization, SmartDecision};
use crate::template::{
    render_destination_dir, render_filename, CompiledTemplate, DestinationTemplatePlan,
};
use crate::validator::validate_config;

pub fn plan_folder_run<F>(
    config: &RulesConfig,
    folder: &WatchedFolder,
    files: &[FileSnapshot],
    mut path_exists: F,
    context: EvaluationContext,
    options: SimulationOptions,
) -> Result<DryRunReport, CoreError>
where
    F: FnMut(&Path) -> bool,
{
    validate_config(config)?;
    let ruleset = CompiledRuleset::compile(config)?;

    plan_folder_core(
        config,
        &ruleset,
        folder,
        files,
        None,
        &mut path_exists,
        context,
        options,
    )
}

pub fn plan_folder_with_compiled<F>(
    config: &RulesConfig,
    ruleset: &CompiledRuleset,
    folder: &WatchedFolder,
    files: &[FileSnapshot],
    path_exists: &mut F,
    context: EvaluationContext,
    options: SimulationOptions,
) -> Result<DryRunReport, CoreError>
where
    F: FnMut(&Path) -> bool,
{
    plan_folder_core(
        config,
        ruleset,
        folder,
        files,
        None,
        path_exists,
        context,
        options,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn plan_folder_with_ai_proposals<F>(
    config: &RulesConfig,
    folder: &WatchedFolder,
    files: &[FileSnapshot],
    ai_proposals: &[AiProposalItem],
    mut path_exists: F,
    context: EvaluationContext,
    options: SimulationOptions,
) -> Result<DryRunReport, CoreError>
where
    F: FnMut(&Path) -> bool,
{
    validate_config(config)?;
    let ruleset = CompiledRuleset::compile(config)?;

    plan_folder_core(
        config,
        &ruleset,
        folder,
        files,
        Some(ai_proposals),
        &mut path_exists,
        context,
        options,
    )
}

pub fn select_files_for_ai<F>(
    config: &RulesConfig,
    folder: &WatchedFolder,
    files: &[FileSnapshot],
    mut path_exists: F,
    context: EvaluationContext,
    options: SimulationOptions,
) -> Result<Vec<FileSnapshot>, CoreError>
where
    F: FnMut(&Path) -> bool,
{
    validate_config(config)?;
    if options.respect_global_pause && config.global_paused {
        return Ok(Vec::new());
    }
    if options.respect_folder_enabled && !folder.enabled {
        return Ok(Vec::new());
    }
    let org = EffectiveOrganization::resolve(&config.organization, folder);
    if !org.uses_ai() || !config.ai.enabled {
        return Ok(Vec::new());
    }

    let ruleset = CompiledRuleset::compile(config)?;
    let exclusion_matcher = ExclusionMatcher::compile(folder, &config.global_exclusions)?;
    let applicable_rules: Vec<&CompiledRule> = if org.runs_manual_rules() {
        ruleset
            .rules
            .iter()
            .filter(|compiled| compiled.rule.enabled && compiled.applies_to_folder(&folder.id))
            .collect()
    } else {
        Vec::new()
    };

    let mut sorted_files: Vec<&FileSnapshot> = files.iter().collect();
    sorted_files.sort_by(|a, b| a.path.cmp(&b.path));

    let mut batch_reserved: HashSet<NormalizedWindowsPath> = HashSet::new();
    let mut selected = Vec::new();
    let cap = config.ai.max_files_per_batch;

    for original_file in sorted_files {
        if selected.len() >= cap {
            break;
        }
        if precheck_file(original_file, &exclusion_matcher).is_some() {
            continue;
        }
        let mut current_file = original_file.clone();
        let mut stopped = false;
        let mut consumed = false;

        for compiled_rule in &applicable_rules {
            if !compiled_rule.matches_file(&current_file, context) {
                continue;
            }
            match plan_single_action(
                compiled_rule,
                &current_file,
                &mut path_exists,
                &mut batch_reserved,
                context,
            )? {
                SinglePlanOutcome::Action(planned) => {
                    if compiled_rule.rule.stop_on_match {
                        stopped = true;
                        break;
                    }
                    match planned.action_kind {
                        PlannedActionKind::Move | PlannedActionKind::Trash => {
                            consumed = true;
                            break;
                        }
                        PlannedActionKind::Rename => {
                            if let Some(new_path) = planned.destination_path {
                                let new_name = new_path
                                    .file_name()
                                    .map(|s| s.to_os_string())
                                    .unwrap_or_default();
                                current_file.path = new_path;
                                current_file.file_name = new_name;
                            }
                        }
                        PlannedActionKind::Copy => {}
                    }
                }
                SinglePlanOutcome::Skipped(_) => {
                    if compiled_rule.rule.stop_on_match {
                        stopped = true;
                        break;
                    }
                }
            }
        }

        if !stopped && !consumed {
            selected.push(current_file);
        }
    }

    Ok(selected)
}

struct FilePlanAccumulator {
    original_path: PathBuf,
    current_file: FileSnapshot,
    actions: Vec<PlannedAction>,
    skipped: Option<SkipReason>,
    eligible_for_smart: bool,
    eligible_for_ai: bool,
}

#[allow(clippy::too_many_arguments)]
fn plan_folder_core<F>(
    config: &RulesConfig,
    ruleset: &CompiledRuleset,
    folder: &WatchedFolder,
    files: &[FileSnapshot],
    ai_proposals: Option<&[AiProposalItem]>,
    path_exists: &mut F,
    context: EvaluationContext,
    options: SimulationOptions,
) -> Result<DryRunReport, CoreError>
where
    F: FnMut(&Path) -> bool,
{
    let mut sorted_files: Vec<&FileSnapshot> = files.iter().collect();
    sorted_files.sort_by(|a, b| a.path.cmp(&b.path));

    let mut report = DryRunReport {
        folder_id: folder.id.clone(),
        folder_path: folder.path.clone(),
        scanned_files: sorted_files.len(),
        planned_actions: Vec::new(),
        skipped_files: Vec::new(),
    };

    if options.respect_global_pause && config.global_paused {
        for file in sorted_files {
            report.skipped_files.push(SkippedFile {
                path: file.path.clone(),
                reason: SkipReason::Paused,
            });
        }
        return Ok(report);
    }

    if options.respect_folder_enabled && !folder.enabled {
        for file in sorted_files {
            report.skipped_files.push(SkippedFile {
                path: file.path.clone(),
                reason: SkipReason::FolderDisabled,
            });
        }
        return Ok(report);
    }

    let exclusion_matcher = ExclusionMatcher::compile(folder, &config.global_exclusions)?;
    let org = EffectiveOrganization::resolve(&config.organization, folder);

    let applicable_rules: Vec<&CompiledRule> = if org.runs_manual_rules() {
        ruleset
            .rules
            .iter()
            .filter(|compiled| compiled.rule.enabled && compiled.applies_to_folder(&folder.id))
            .collect()
    } else {
        Vec::new()
    };

    let mut batch_reserved: HashSet<NormalizedWindowsPath> = HashSet::new();
    let mut accumulators = Vec::with_capacity(sorted_files.len());

    for original_file in sorted_files {
        if let Some(skip_reason) = precheck_file(original_file, &exclusion_matcher) {
            accumulators.push(FilePlanAccumulator {
                original_path: original_file.path.clone(),
                current_file: original_file.clone(),
                actions: Vec::new(),
                skipped: Some(skip_reason),
                eligible_for_smart: false,
                eligible_for_ai: false,
            });
            continue;
        }

        let mut current_file = original_file.clone();
        let mut matched_any_rule = false;
        let mut stopped_by_manual = false;
        let mut consumed_by_manual = false;
        let mut last_non_action_skip: Option<SkipReason> = None;
        let mut file_actions = Vec::new();

        for compiled_rule in &applicable_rules {
            if !compiled_rule.matches_file(&current_file, context) {
                continue;
            }
            matched_any_rule = true;

            match plan_single_action(
                compiled_rule,
                &current_file,
                path_exists,
                &mut batch_reserved,
                context,
            )? {
                SinglePlanOutcome::Action(planned) => {
                    let action_kind = planned.action_kind;
                    let maybe_dest = planned.destination_path.clone();
                    file_actions.push(planned);

                    if compiled_rule.rule.stop_on_match {
                        stopped_by_manual = true;
                        break;
                    }
                    match action_kind {
                        PlannedActionKind::Move | PlannedActionKind::Trash => {
                            consumed_by_manual = true;
                            break;
                        }
                        PlannedActionKind::Rename => {
                            if let Some(new_path) = maybe_dest {
                                let new_name = new_path
                                    .file_name()
                                    .map(|s| s.to_os_string())
                                    .unwrap_or_default();
                                current_file.path = new_path;
                                current_file.file_name = new_name;
                            }
                        }
                        PlannedActionKind::Copy => {}
                    }
                }
                SinglePlanOutcome::Skipped(reason) => {
                    last_non_action_skip = Some(reason);
                    if compiled_rule.rule.stop_on_match {
                        stopped_by_manual = true;
                        break;
                    }
                }
            }
        }

        let manual_open = !stopped_by_manual && !consumed_by_manual;
        let eligible_for_smart = org.uses_smart_phase() && manual_open;
        let eligible_for_ai = org.uses_ai() && config.ai.enabled && manual_open;

        let skipped = if file_actions.is_empty() && !eligible_for_smart && !eligible_for_ai {
            Some(if !matched_any_rule {
                SkipReason::NoMatchingRule
            } else {
                last_non_action_skip.unwrap_or(SkipReason::NoMatchingRule)
            })
        } else {
            None
        };

        accumulators.push(FilePlanAccumulator {
            original_path: original_file.path.clone(),
            current_file,
            actions: file_actions,
            skipped,
            eligible_for_smart,
            eligible_for_ai,
        });
    }

    if org.uses_smart_phase() {
        let smart_inputs: Vec<&FileSnapshot> = accumulators
            .iter()
            .filter(|acc| acc.eligible_for_smart)
            .map(|acc| &acc.current_file)
            .collect();
        let smart_decisions = build_smart_plan(&smart_inputs, &org, context);

        for acc in &mut accumulators {
            if !acc.eligible_for_smart {
                continue;
            }
            if let Some(decision) = smart_decisions.get(&acc.current_file.path) {
                match finalize_smart_action(
                    folder,
                    decision,
                    &acc.current_file,
                    path_exists,
                    &mut batch_reserved,
                )? {
                    SinglePlanOutcome::Action(planned) => {
                        acc.actions.push(planned);
                    }
                    SinglePlanOutcome::Skipped(reason) => {
                        if acc.actions.is_empty() {
                            acc.skipped = Some(reason);
                        }
                    }
                }
            } else if acc.actions.is_empty() {
                acc.skipped = Some(SkipReason::NoMatchingRule);
            }
        }
    }

    if org.uses_ai() {
        let mut proposal_by_norm: HashMap<NormalizedWindowsPath, &AiProposalItem> = HashMap::new();
        if let Some(list) = ai_proposals {
            for item in list {
                if let Ok(norm) = NormalizedWindowsPath::parse(&item.source_path) {
                    proposal_by_norm.insert(norm, item);
                }
            }
        }

        for acc in &mut accumulators {
            if !acc.eligible_for_ai {
                continue;
            }
            let current_norm = NormalizedWindowsPath::parse(&acc.current_file.path).ok();
            let proposal = current_norm.and_then(|norm| proposal_by_norm.get(&norm).copied());
            if let Some(prop) = proposal {
                match finalize_ai_action(
                    folder,
                    prop,
                    &acc.current_file,
                    path_exists,
                    &mut batch_reserved,
                )? {
                    SinglePlanOutcome::Action(planned) => {
                        acc.actions.push(planned);
                    }
                    SinglePlanOutcome::Skipped(reason) => {
                        if acc.actions.is_empty() {
                            acc.skipped = Some(reason);
                        }
                    }
                }
            } else if acc.actions.is_empty() {
                acc.skipped = Some(SkipReason::NoMatchingRule);
            }
        }
    }

    for acc in accumulators {
        if acc.actions.is_empty() {
            report.skipped_files.push(SkippedFile {
                path: acc.original_path,
                reason: acc.skipped.unwrap_or(SkipReason::NoMatchingRule),
            });
        } else {
            report.planned_actions.extend(acc.actions);
        }
    }

    Ok(report)
}

enum SinglePlanOutcome {
    Action(PlannedAction),
    Skipped(SkipReason),
}

fn precheck_file(file: &FileSnapshot, exclusions: &ExclusionMatcher) -> Option<SkipReason> {
    if file.is_dir {
        if exclusions.matches_directory(&file.path, file.relative_path.as_deref()) {
            return Some(SkipReason::Excluded {
                detail: "matched exclusion rule".to_owned(),
            });
        }
        return Some(SkipReason::Directory);
    }
    if file.is_symlink || file.is_reparse_point {
        return Some(SkipReason::SymlinkOrReparsePoint);
    }
    if exclusions.matches_file(&file.path, file.relative_path.as_deref()) {
        return Some(SkipReason::Excluded {
            detail: "matched exclusion rule".to_owned(),
        });
    }
    if is_ignored_temp_extension(&file.path) {
        return Some(SkipReason::TempDownloadExtension);
    }
    if let Err(err) = validate_file_safety(&file.path) {
        return Some(SkipReason::ProtectedSourcePath {
            detail: err.to_string(),
        });
    }
    None
}

fn plan_single_action<F>(
    compiled_rule: &CompiledRule,
    file: &FileSnapshot,
    path_exists: &mut F,
    batch_reserved: &mut HashSet<NormalizedWindowsPath>,
    context: EvaluationContext,
) -> Result<SinglePlanOutcome, CoreError>
where
    F: FnMut(&Path) -> bool,
{
    let rule_reason = Some(format!("Regla: {}", compiled_rule.rule.name));
    match &compiled_rule.action {
        CompiledAction::Trash => Ok(SinglePlanOutcome::Action(PlannedAction {
            rule_id: compiled_rule.rule.id.clone(),
            rule_name: compiled_rule.rule.name.clone(),
            action_kind: PlannedActionKind::Trash,
            source_path: file.path.clone(),
            destination_path: None,
            intended_destination_path: None,
            collision_resolved: false,
            file_size: file.size_bytes,
            reason_label: rule_reason,
        })),
        CompiledAction::Rename { template } => {
            let Some(parent) = file.path.parent() else {
                return Ok(SinglePlanOutcome::Skipped(SkipReason::BlockedDestination {
                    detail: "source file has no parent directory".to_owned(),
                }));
            };
            let new_name =
                match render_filename(template, &file.path, file.modified_unix_secs, context) {
                    Ok(name) => name,
                    Err(err) => {
                        return Ok(SinglePlanOutcome::Skipped(
                            SkipReason::InvalidTemplateRender {
                                detail: err.to_string(),
                            },
                        ));
                    }
                };
            let desired_path = parent.join(new_name);
            finalize_path_action(
                &compiled_rule.rule.id,
                &compiled_rule.rule.name,
                rule_reason,
                PlannedActionKind::Rename,
                file,
                desired_path,
                true,
                false,
                path_exists,
                batch_reserved,
            )
        }
        CompiledAction::Move {
            dest_plan,
            rename_template,
        } => plan_transfer_action(
            compiled_rule,
            PlannedActionKind::Move,
            true,
            dest_plan,
            rename_template.as_ref(),
            file,
            path_exists,
            batch_reserved,
            context,
        ),
        CompiledAction::Copy {
            dest_plan,
            rename_template,
        } => plan_transfer_action(
            compiled_rule,
            PlannedActionKind::Copy,
            false,
            dest_plan,
            rename_template.as_ref(),
            file,
            path_exists,
            batch_reserved,
            context,
        ),
    }
}

#[allow(clippy::too_many_arguments)]
fn plan_transfer_action<F>(
    compiled_rule: &CompiledRule,
    action_kind: PlannedActionKind,
    skip_if_same_file: bool,
    dest_plan: &DestinationTemplatePlan,
    rename_template: Option<&CompiledTemplate>,
    file: &FileSnapshot,
    path_exists: &mut F,
    batch_reserved: &mut HashSet<NormalizedWindowsPath>,
    context: EvaluationContext,
) -> Result<SinglePlanOutcome, CoreError>
where
    F: FnMut(&Path) -> bool,
{
    let dest_dir =
        match render_destination_dir(dest_plan, &file.path, file.modified_unix_secs, context) {
            Ok(dir) => dir,
            Err(err) => {
                return Ok(SinglePlanOutcome::Skipped(SkipReason::BlockedDestination {
                    detail: err.to_string(),
                }));
            }
        };

    let target_name = match rename_template {
        Some(tpl) => match render_filename(tpl, &file.path, file.modified_unix_secs, context) {
            Ok(name) => name,
            Err(err) => {
                return Ok(SinglePlanOutcome::Skipped(
                    SkipReason::InvalidTemplateRender {
                        detail: err.to_string(),
                    },
                ));
            }
        },
        None => file.file_name.clone(),
    };

    let desired_path = dest_dir.join(target_name);
    finalize_path_action(
        &compiled_rule.rule.id,
        &compiled_rule.rule.name,
        Some(format!("Regla: {}", compiled_rule.rule.name)),
        action_kind,
        file,
        desired_path,
        skip_if_same_file,
        false,
        path_exists,
        batch_reserved,
    )
}

fn finalize_smart_action<F>(
    folder: &WatchedFolder,
    decision: &SmartDecision,
    file: &FileSnapshot,
    path_exists: &mut F,
    batch_reserved: &mut HashSet<NormalizedWindowsPath>,
) -> Result<SinglePlanOutcome, CoreError>
where
    F: FnMut(&Path) -> bool,
{
    let desired_path = folder
        .path
        .join(&decision.relative_subpath)
        .join(&file.file_name);
    finalize_path_action(
        &decision.rule_id,
        &decision.rule_name,
        Some(decision.reason_label.clone()),
        PlannedActionKind::Move,
        file,
        desired_path,
        true,
        true,
        path_exists,
        batch_reserved,
    )
}

fn finalize_ai_action<F>(
    folder: &WatchedFolder,
    proposal: &AiProposalItem,
    file: &FileSnapshot,
    path_exists: &mut F,
    batch_reserved: &mut HashSet<NormalizedWindowsPath>,
) -> Result<SinglePlanOutcome, CoreError>
where
    F: FnMut(&Path) -> bool,
{
    let rel_subpath = match sanitize_ai_relative_subpath(&proposal.target_subfolder) {
        Ok(rel) => rel,
        Err(detail) => {
            return Ok(SinglePlanOutcome::Skipped(SkipReason::BlockedDestination {
                detail,
            }));
        }
    };
    let target_filename =
        match sanitize_ai_filename(proposal.suggested_filename.as_deref(), &file.file_name) {
            Ok(name) => name,
            Err(detail) => {
                return Ok(SinglePlanOutcome::Skipped(SkipReason::BlockedDestination {
                    detail,
                }));
            }
        };

    let desired_path = folder.path.join(&rel_subpath).join(target_filename);
    finalize_path_action(
        "ai:organized",
        "Organización con IA",
        Some(format_ai_reason_label(&proposal.reason)),
        PlannedActionKind::Move,
        file,
        desired_path,
        true,
        true,
        path_exists,
        batch_reserved,
    )
}

#[allow(clippy::too_many_arguments)]
fn finalize_path_action<F>(
    rule_id: &str,
    rule_name: &str,
    reason_label: Option<String>,
    action_kind: PlannedActionKind,
    file: &FileSnapshot,
    desired_path: PathBuf,
    skip_if_same_file: bool,
    skip_if_normalized_same: bool,
    path_exists: &mut F,
    batch_reserved: &mut HashSet<NormalizedWindowsPath>,
) -> Result<SinglePlanOutcome, CoreError>
where
    F: FnMut(&Path) -> bool,
{
    if let Err(err) = validate_file_safety(&desired_path) {
        return Ok(SinglePlanOutcome::Skipped(SkipReason::BlockedDestination {
            detail: err.to_string(),
        }));
    }

    if skip_if_same_file && desired_path.as_os_str() == file.path.as_os_str() {
        return Ok(SinglePlanOutcome::Skipped(SkipReason::DestinationUnchanged));
    }

    let source_norm = NormalizedWindowsPath::parse(&file.path).ok();
    let desired_norm = NormalizedWindowsPath::parse(&desired_path).ok();

    if skip_if_same_file
        && skip_if_normalized_same
        && source_norm.is_some()
        && source_norm == desired_norm
    {
        return Ok(SinglePlanOutcome::Skipped(SkipReason::DestinationUnchanged));
    }

    let resolved_path = if skip_if_same_file
        && source_norm.is_some()
        && source_norm == desired_norm
        && !batch_reserved
            .iter()
            .any(|reserved| Some(reserved) == desired_norm.as_ref())
    {
        desired_path.clone()
    } else {
        resolve_collision(&desired_path, |candidate| {
            if let Ok(norm) = NormalizedWindowsPath::parse(candidate) {
                if batch_reserved.contains(&norm) {
                    return true;
                }
            }
            path_exists(candidate)
        })?
    };

    if let Ok(norm) = NormalizedWindowsPath::parse(&resolved_path) {
        batch_reserved.insert(norm);
    }

    let collision_resolved = resolved_path.as_os_str() != desired_path.as_os_str();

    Ok(SinglePlanOutcome::Action(PlannedAction {
        rule_id: rule_id.to_owned(),
        rule_name: rule_name.to_owned(),
        action_kind,
        source_path: file.path.clone(),
        destination_path: Some(resolved_path),
        intended_destination_path: Some(desired_path),
        collision_resolved,
        file_size: file.size_bytes,
        reason_label,
    }))
}
