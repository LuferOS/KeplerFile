use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::collision::resolve_collision;
use crate::error::CoreError;
use crate::evaluator::{CompiledAction, CompiledRule, CompiledRuleset};
use crate::models::{
    DryRunReport, EvaluationContext, FileSnapshot, PlannedAction, PlannedActionKind, RulesConfig,
    SimulationOptions, SkipReason, SkippedFile, WatchedFolder,
};
use crate::safety::{is_ignored_temp_extension, validate_file_safety, NormalizedWindowsPath};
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

    plan_folder_with_compiled(
        config.global_paused,
        &ruleset,
        folder,
        files,
        &mut path_exists,
        context,
        options,
    )
}

pub fn plan_folder_with_compiled<F>(
    global_paused: bool,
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
    let mut sorted_files: Vec<&FileSnapshot> = files.iter().collect();
    sorted_files.sort_by(|a, b| a.path.cmp(&b.path));

    let mut report = DryRunReport {
        folder_id: folder.id.clone(),
        folder_path: folder.path.clone(),
        scanned_files: sorted_files.len(),
        planned_actions: Vec::new(),
        skipped_files: Vec::new(),
    };

    if options.respect_global_pause && global_paused {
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

    let applicable_rules: Vec<&CompiledRule> = ruleset
        .rules
        .iter()
        .filter(|compiled| compiled.rule.enabled && compiled.applies_to_folder(&folder.id))
        .collect();

    let mut batch_reserved: HashSet<NormalizedWindowsPath> = HashSet::new();

    for original_file in sorted_files {
        if let Some(skip_reason) = precheck_file(original_file) {
            report.skipped_files.push(SkippedFile {
                path: original_file.path.clone(),
                reason: skip_reason,
            });
            continue;
        }

        let mut current_file = original_file.clone();
        let mut matched_any_rule = false;
        let mut recorded_action = false;
        let mut last_non_action_skip: Option<SkipReason> = None;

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
                    report.planned_actions.push(planned);
                    recorded_action = true;

                    if compiled_rule.rule.stop_on_match {
                        break;
                    }
                    match action_kind {
                        PlannedActionKind::Move | PlannedActionKind::Trash => break,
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
                        break;
                    }
                }
            }
        }

        if !recorded_action {
            let reason = if !matched_any_rule {
                SkipReason::NoMatchingRule
            } else {
                last_non_action_skip.unwrap_or(SkipReason::NoMatchingRule)
            };
            report.skipped_files.push(SkippedFile {
                path: original_file.path.clone(),
                reason,
            });
        }
    }

    Ok(report)
}

enum SinglePlanOutcome {
    Action(PlannedAction),
    Skipped(SkipReason),
}

fn precheck_file(file: &FileSnapshot) -> Option<SkipReason> {
    if file.is_dir {
        return Some(SkipReason::Directory);
    }
    if file.is_symlink || file.is_reparse_point {
        return Some(SkipReason::SymlinkOrReparsePoint);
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
                compiled_rule,
                PlannedActionKind::Rename,
                file,
                desired_path,
                true,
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
        compiled_rule,
        action_kind,
        file,
        desired_path,
        skip_if_same_file,
        path_exists,
        batch_reserved,
    )
}

fn finalize_path_action<F>(
    compiled_rule: &CompiledRule,
    action_kind: PlannedActionKind,
    file: &FileSnapshot,
    desired_path: PathBuf,
    skip_if_same_file: bool,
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
        rule_id: compiled_rule.rule.id.clone(),
        rule_name: compiled_rule.rule.name.clone(),
        action_kind,
        source_path: file.path.clone(),
        destination_path: Some(resolved_path),
        intended_destination_path: Some(desired_path),
        collision_resolved,
        file_size: file.size_bytes,
    }))
}
