use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use keplerfile_core::{
    plan_folder_run, plan_folder_with_ai_proposals, select_files_for_ai, validate_file_safety,
    DryRunReport, EffectiveOrganization, EvaluationContext, ExclusionEntry, ExclusionMatcher,
    FileSnapshot, NormalizedWindowsPath, PlannedAction, PlannedActionKind, RulesConfig,
    SimulationOptions, WatchedFolder,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::ai::run_ai_pipeline;
use crate::content::ContentExtractOptions;
use crate::echo::EchoSuppressor;
use crate::error::EngineError;
use crate::history::{HistoryEntry, HistoryStatus, HistoryStore, NewHistoryEntry};
use crate::secrets::SecretProvider;
use crate::windows_fs::{
    copy_file_safely, current_unix_secs, move_file_exact_no_collision, move_file_with_fallback,
    scan_folder_snapshots_with_options, snapshot_file, wait_until_unlocked, RetryPolicy,
    UnlockOutcome,
};

const MAX_EXISTING_SUBFOLDERS_HINT: usize = 80;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LockedFileSkipped {
    pub path: PathBuf,
    pub attempts: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchExecutionReport {
    pub batch_id: String,
    pub executed: Vec<HistoryEntry>,
    pub locked_files: Vec<LockedFileSkipped>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchUndoReport {
    pub batch_id: String,
    pub reverted: Vec<HistoryEntry>,
    pub manual_recycle_bin: Vec<HistoryEntry>,
}

pub fn resolve_content_extract_options(
    config: &RulesConfig,
    folder: &WatchedFolder,
) -> ContentExtractOptions {
    let org = EffectiveOrganization::resolve(&config.organization, folder);
    let ai_wants_content = org.uses_ai() && config.ai.enabled && config.ai.send_document_content;
    ContentExtractOptions {
        enabled: config.organization.enable_content_scan || ai_wants_content,
        max_content_scan_mb: config.organization.max_content_scan_mb,
    }
}

pub fn collect_existing_subfolders(
    folder: &WatchedFolder,
    global_exclusions: &[ExclusionEntry],
) -> Vec<String> {
    let Ok(entries) = fs::read_dir(&folder.path) else {
        return Vec::new();
    };
    let matcher = ExclusionMatcher::compile(folder, global_exclusions).ok();
    let mut names = Vec::new();

    for entry_res in entries {
        let Ok(entry) = entry_res else {
            continue;
        };
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if !file_type.is_dir() || file_type.is_symlink() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        if let Some(ref ex) = matcher {
            let entry_path = entry.path();
            let rel_path = Path::new(&name);
            if ex.matches_directory(&entry_path, Some(rel_path)) {
                continue;
            }
        }
        names.push(name);
    }

    names.sort_by_key(|a| a.to_ascii_lowercase());
    names.truncate(MAX_EXISTING_SUBFOLDERS_HINT);
    names
}

pub fn run_dry_run_on_disk(
    config: &RulesConfig,
    folder_id: &str,
    utc_offset_secs: i32,
) -> Result<DryRunReport, EngineError> {
    let folder = find_watched_folder(config, folder_id)?;
    let extract_options = resolve_content_extract_options(config, &folder);
    let snapshots =
        scan_folder_snapshots_with_options(&folder, &config.global_exclusions, extract_options)?;
    let context = EvaluationContext {
        now_unix_secs: current_unix_secs(),
        utc_offset_secs,
    };

    let report = plan_folder_run(
        config,
        &folder,
        &snapshots,
        |p| p.exists(),
        context,
        SimulationOptions::dry_run(),
    )?;

    Ok(report)
}

pub async fn run_dry_run_with_ai_on_disk(
    config: &RulesConfig,
    folder_id: &str,
    utc_offset_secs: i32,
    secrets: &dyn SecretProvider,
) -> Result<DryRunReport, EngineError> {
    let folder = find_watched_folder(config, folder_id)?;
    let (snapshots, existing_subdirs) = scan_folder_and_subdirs(config, &folder).await?;
    plan_folder_with_optional_ai(
        config,
        &folder,
        &snapshots,
        &existing_subdirs,
        utc_offset_secs,
        SimulationOptions::dry_run(),
        secrets,
    )
    .await
}

pub async fn execute_folder_once(
    config: &RulesConfig,
    folder: &WatchedFolder,
    snapshots: &[FileSnapshot],
    history: &HistoryStore,
    echo: Option<&EchoSuppressor>,
    retry_policy: RetryPolicy,
    utc_offset_secs: i32,
) -> Result<BatchExecutionReport, EngineError> {
    let context = EvaluationContext {
        now_unix_secs: current_unix_secs(),
        utc_offset_secs,
    };

    let report = plan_folder_run(
        config,
        folder,
        snapshots,
        |p| p.exists(),
        context,
        SimulationOptions::live(),
    )?;

    execute_planned_actions_with_context(
        &report.planned_actions,
        &folder.id,
        &folder.name,
        history,
        echo,
        retry_policy,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn execute_folder_with_ai_once(
    config: &RulesConfig,
    folder: &WatchedFolder,
    snapshots: &[FileSnapshot],
    history: &HistoryStore,
    echo: Option<&EchoSuppressor>,
    retry_policy: RetryPolicy,
    utc_offset_secs: i32,
    secrets: &dyn SecretProvider,
) -> Result<BatchExecutionReport, EngineError> {
    let folder_clone = folder.clone();
    let global_exclusions = config.global_exclusions.clone();
    let existing_subdirs = tokio::task::spawn_blocking(move || {
        collect_existing_subfolders(&folder_clone, &global_exclusions)
    })
    .await
    .map_err(|err| EngineError::Config(err.to_string()))?;

    let report = plan_folder_with_optional_ai(
        config,
        folder,
        snapshots,
        &existing_subdirs,
        utc_offset_secs,
        SimulationOptions::live(),
        secrets,
    )
    .await?;

    execute_planned_actions_with_context(
        &report.planned_actions,
        &folder.id,
        &folder.name,
        history,
        echo,
        retry_policy,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn execute_folder_by_id_with_ai_on_disk(
    config: &RulesConfig,
    folder_id: &str,
    history: &HistoryStore,
    echo: Option<&EchoSuppressor>,
    retry_policy: RetryPolicy,
    utc_offset_secs: i32,
    secrets: &dyn SecretProvider,
) -> Result<BatchExecutionReport, EngineError> {
    let folder = find_watched_folder(config, folder_id)?;
    let (snapshots, existing_subdirs) = scan_folder_and_subdirs(config, &folder).await?;
    let report = plan_folder_with_optional_ai(
        config,
        &folder,
        &snapshots,
        &existing_subdirs,
        utc_offset_secs,
        SimulationOptions::live(),
        secrets,
    )
    .await?;

    execute_planned_actions_with_context(
        &report.planned_actions,
        &folder.id,
        &folder.name,
        history,
        echo,
        retry_policy,
    )
    .await
}

fn find_watched_folder(
    config: &RulesConfig,
    folder_id: &str,
) -> Result<WatchedFolder, EngineError> {
    config
        .watched_folders
        .iter()
        .find(|f| f.id == folder_id)
        .cloned()
        .ok_or_else(|| EngineError::Config(format!("watched folder '{folder_id}' was not found")))
}

async fn scan_folder_and_subdirs(
    config: &RulesConfig,
    folder: &WatchedFolder,
) -> Result<(Vec<FileSnapshot>, Vec<String>), EngineError> {
    let folder_clone = folder.clone();
    let global_exclusions = config.global_exclusions.clone();
    let extract_options = resolve_content_extract_options(config, folder);

    tokio::task::spawn_blocking(move || {
        let snapshots =
            scan_folder_snapshots_with_options(&folder_clone, &global_exclusions, extract_options)?;
        let existing_subdirs = collect_existing_subfolders(&folder_clone, &global_exclusions);
        Ok::<(Vec<FileSnapshot>, Vec<String>), EngineError>((snapshots, existing_subdirs))
    })
    .await
    .map_err(|err| EngineError::Config(err.to_string()))?
}

async fn plan_folder_with_optional_ai(
    config: &RulesConfig,
    folder: &WatchedFolder,
    snapshots: &[FileSnapshot],
    existing_subdirs: &[String],
    utc_offset_secs: i32,
    options: SimulationOptions,
    secrets: &dyn SecretProvider,
) -> Result<DryRunReport, EngineError> {
    let org = EffectiveOrganization::resolve(&config.organization, folder);
    let context = EvaluationContext {
        now_unix_secs: current_unix_secs(),
        utc_offset_secs,
    };

    if !org.uses_ai() {
        return Ok(plan_folder_run(
            config,
            folder,
            snapshots,
            |p| p.exists(),
            context,
            options,
        )?);
    }

    if !config.ai.enabled {
        return Err(EngineError::Ai(
            "la carpeta usa organización con IA, pero la IA está desactivada en Ajustes".to_owned(),
        ));
    }

    let candidates =
        select_files_for_ai(config, folder, snapshots, |p| p.exists(), context, options)?;
    let proposals = if candidates.is_empty() {
        Vec::new()
    } else {
        run_ai_pipeline(config, folder, &candidates, existing_subdirs, secrets).await?
    };

    Ok(plan_folder_with_ai_proposals(
        config,
        folder,
        snapshots,
        &proposals,
        |p| p.exists(),
        context,
        options,
    )?)
}

pub async fn execute_planned_actions(
    actions: &[PlannedAction],
    history: &HistoryStore,
    echo: Option<&EchoSuppressor>,
    retry_policy: RetryPolicy,
) -> Result<BatchExecutionReport, EngineError> {
    execute_planned_actions_with_context(actions, "", "", history, echo, retry_policy).await
}

pub async fn execute_planned_actions_with_context(
    actions: &[PlannedAction],
    folder_id: &str,
    folder_name: &str,
    history: &HistoryStore,
    echo: Option<&EchoSuppressor>,
    retry_policy: RetryPolicy,
) -> Result<BatchExecutionReport, EngineError> {
    let batch_id = Uuid::new_v4().to_string();
    let mut pending_history = Vec::new();
    let mut locked_files = Vec::new();

    for action in actions {
        validate_file_safety(&action.source_path)?;
        if let Some(dest) = &action.destination_path {
            validate_file_safety(dest)?;
        }

        match wait_until_unlocked(&action.source_path, retry_policy).await? {
            UnlockOutcome::Unlocked => {}
            UnlockOutcome::Missing => continue,
            UnlockOutcome::StillLocked { attempts } => {
                locked_files.push(LockedFileSkipped {
                    path: action.source_path.clone(),
                    attempts,
                });
                continue;
            }
        }

        let Some(current_snapshot) = snapshot_file(&action.source_path, None)? else {
            continue;
        };
        if current_snapshot.is_dir
            || current_snapshot.is_symlink
            || current_snapshot.is_reparse_point
        {
            continue;
        }

        let now_ts = current_unix_secs();
        let entry_id = Uuid::new_v4().to_string();
        let strategy_label = action
            .reason_label
            .clone()
            .unwrap_or_else(|| action.rule_name.clone());

        match action.action_kind {
            PlannedActionKind::Move | PlannedActionKind::Rename => {
                let Some(desired_dest) = action.destination_path.as_ref() else {
                    continue;
                };
                let (actual_dest, size) =
                    move_file_with_fallback(&action.source_path, desired_dest, echo)?;
                pending_history.push(NewHistoryEntry {
                    id: entry_id,
                    batch_id: batch_id.clone(),
                    folder_id: folder_id.to_owned(),
                    folder_name: folder_name.to_owned(),
                    rule_id: action.rule_id.clone(),
                    rule_name: action.rule_name.clone(),
                    strategy_label,
                    action_type: action.action_kind,
                    source_path: action.source_path.to_string_lossy().into_owned(),
                    dest_path: Some(actual_dest.to_string_lossy().into_owned()),
                    file_size: size,
                    modified_at: current_snapshot.modified_unix_secs,
                    timestamp: now_ts,
                    status: HistoryStatus::Applied,
                });
            }
            PlannedActionKind::Copy => {
                let Some(desired_dest) = action.destination_path.as_ref() else {
                    continue;
                };
                let (actual_dest, size) =
                    copy_file_safely(&action.source_path, desired_dest, echo)?;
                pending_history.push(NewHistoryEntry {
                    id: entry_id,
                    batch_id: batch_id.clone(),
                    folder_id: folder_id.to_owned(),
                    folder_name: folder_name.to_owned(),
                    rule_id: action.rule_id.clone(),
                    rule_name: action.rule_name.clone(),
                    strategy_label,
                    action_type: PlannedActionKind::Copy,
                    source_path: action.source_path.to_string_lossy().into_owned(),
                    dest_path: Some(actual_dest.to_string_lossy().into_owned()),
                    file_size: size,
                    modified_at: current_snapshot.modified_unix_secs,
                    timestamp: now_ts,
                    status: HistoryStatus::Applied,
                });
            }
            PlannedActionKind::Trash => {
                if let Some(suppressor) = echo {
                    suppressor.record(&action.source_path);
                }
                trash::delete(&action.source_path).map_err(|err| EngineError::Trash {
                    path: action.source_path.clone(),
                    message: err.to_string(),
                })?;
                pending_history.push(NewHistoryEntry {
                    id: entry_id,
                    batch_id: batch_id.clone(),
                    folder_id: folder_id.to_owned(),
                    folder_name: folder_name.to_owned(),
                    rule_id: action.rule_id.clone(),
                    rule_name: action.rule_name.clone(),
                    strategy_label,
                    action_type: PlannedActionKind::Trash,
                    source_path: action.source_path.to_string_lossy().into_owned(),
                    dest_path: None,
                    file_size: current_snapshot.size_bytes,
                    modified_at: current_snapshot.modified_unix_secs,
                    timestamp: now_ts,
                    status: HistoryStatus::ManualRecycleBin,
                });
            }
        }
    }

    let executed = if pending_history.is_empty() {
        Vec::new()
    } else {
        history.record_batch(&pending_history)?
    };

    Ok(BatchExecutionReport {
        batch_id,
        executed,
        locked_files,
    })
}

pub fn undo_entry(
    history: &HistoryStore,
    id: &str,
    echo: Option<&EchoSuppressor>,
) -> Result<HistoryEntry, EngineError> {
    let entry = history
        .get_entry(id)?
        .ok_or_else(|| EngineError::HistoryEntryNotFound { id: id.to_owned() })?;

    validate_entry_undoable(&entry)?;
    verify_destination_matches(&entry)?;

    let source_path = PathBuf::from(&entry.source_path);
    let dest_path = entry_dest_path(&entry)?;

    validate_file_safety(&source_path)?;
    validate_file_safety(&dest_path)?;

    revert_single_entry(&entry, &source_path, &dest_path, echo)?;
    history.mark_undone(&entry.id)?;

    let mut updated = entry;
    updated.status = HistoryStatus::Undone;
    Ok(updated)
}

pub fn undo_batch(
    history: &HistoryStore,
    batch_id: &str,
    echo: Option<&EchoSuppressor>,
) -> Result<BatchUndoReport, EngineError> {
    let entries = history.list_batch_entries_desc(batch_id)?;
    if entries.is_empty() {
        return Err(EngineError::BatchNotFound {
            batch_id: batch_id.to_owned(),
        });
    }

    let mut applied = Vec::new();
    let mut manual_recycle_bin = Vec::new();

    for entry in &entries {
        match entry.status {
            HistoryStatus::Applied => {
                if entry.action_type == PlannedActionKind::Trash {
                    manual_recycle_bin.push(entry.clone());
                } else {
                    applied.push(entry.clone());
                }
            }
            HistoryStatus::ManualRecycleBin => {
                manual_recycle_bin.push(entry.clone());
            }
            HistoryStatus::Undone | HistoryStatus::Failed => {}
        }
    }

    if applied.is_empty() {
        if let Some(first_trash) = manual_recycle_bin.first() {
            return Err(EngineError::TrashRequiresManualRestore {
                id: first_trash.id.clone(),
                source_path: PathBuf::from(&first_trash.source_path),
            });
        }
        return Err(EngineError::AlreadyUndone {
            id: entries[0].id.clone(),
        });
    }

    preflight_validate_batch_undo(&applied)?;

    let mut reverted_ids = Vec::with_capacity(applied.len());
    let mut reverted = Vec::with_capacity(applied.len());

    for entry in applied {
        let source_path = PathBuf::from(&entry.source_path);
        let dest_path = entry_dest_path(&entry)?;
        revert_single_entry(&entry, &source_path, &dest_path, echo)?;
        reverted_ids.push(entry.id.clone());
        let mut updated = entry;
        updated.status = HistoryStatus::Undone;
        reverted.push(updated);
    }

    history.mark_batch_undone(&reverted_ids)?;

    Ok(BatchUndoReport {
        batch_id: batch_id.to_owned(),
        reverted,
        manual_recycle_bin,
    })
}

fn validate_entry_undoable(entry: &HistoryEntry) -> Result<(), EngineError> {
    if entry.action_type == PlannedActionKind::Trash
        || entry.status == HistoryStatus::ManualRecycleBin
    {
        return Err(EngineError::TrashRequiresManualRestore {
            id: entry.id.clone(),
            source_path: PathBuf::from(&entry.source_path),
        });
    }
    match entry.status {
        HistoryStatus::Applied => Ok(()),
        HistoryStatus::Undone => Err(EngineError::AlreadyUndone {
            id: entry.id.clone(),
        }),
        HistoryStatus::ManualRecycleBin => Err(EngineError::TrashRequiresManualRestore {
            id: entry.id.clone(),
            source_path: PathBuf::from(&entry.source_path),
        }),
        HistoryStatus::Failed => Err(EngineError::EntryNotUndoable {
            id: entry.id.clone(),
            status: entry.status.as_str().to_owned(),
        }),
    }
}

fn entry_dest_path(entry: &HistoryEntry) -> Result<PathBuf, EngineError> {
    entry
        .dest_path
        .as_ref()
        .map(PathBuf::from)
        .ok_or_else(|| EngineError::UndoDestinationMissing {
            path: PathBuf::from(&entry.source_path),
        })
}

fn verify_destination_matches(entry: &HistoryEntry) -> Result<(), EngineError> {
    let dest_path = entry_dest_path(entry)?;
    let meta = match fs::symlink_metadata(&dest_path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Err(EngineError::UndoDestinationMissing { path: dest_path });
        }
        Err(source) => {
            return Err(EngineError::Io {
                context: "inspecting destination file before undo".to_owned(),
                path: dest_path,
                source,
            });
        }
    };
    if meta.is_dir() || meta.file_type().is_symlink() {
        return Err(EngineError::UndoDestinationMissing { path: dest_path });
    }
    let actual_size = meta.len();
    if actual_size != entry.file_size {
        return Err(EngineError::UndoSizeMismatch {
            path: dest_path,
            expected: entry.file_size,
            actual: actual_size,
        });
    }
    Ok(())
}

fn preflight_validate_batch_undo(applied: &[HistoryEntry]) -> Result<(), EngineError> {
    let mut freed_paths: HashSet<NormalizedWindowsPath> = HashSet::new();
    let mut newly_occupied: HashSet<NormalizedWindowsPath> = HashSet::new();

    for entry in applied {
        verify_destination_matches(entry)?;

        let source_path = PathBuf::from(&entry.source_path);
        let dest_path = entry_dest_path(entry)?;
        validate_file_safety(&source_path)?;
        validate_file_safety(&dest_path)?;

        let src_norm = NormalizedWindowsPath::parse(&source_path)?;
        let dst_norm = NormalizedWindowsPath::parse(&dest_path)?;

        match entry.action_type {
            PlannedActionKind::Move | PlannedActionKind::Rename => {
                let case_only_same_file =
                    source_path.as_os_str() != dest_path.as_os_str() && src_norm == dst_norm;
                if !case_only_same_file {
                    let exists_on_disk = source_path.exists() && !freed_paths.contains(&src_norm);
                    if exists_on_disk || newly_occupied.contains(&src_norm) {
                        return Err(EngineError::UndoSourceCollision { source_path });
                    }
                }
                newly_occupied.remove(&dst_norm);
                freed_paths.insert(dst_norm);
                newly_occupied.insert(src_norm);
            }
            PlannedActionKind::Copy => {
                freed_paths.insert(dst_norm);
            }
            PlannedActionKind::Trash => {}
        }
    }

    Ok(())
}

fn revert_single_entry(
    entry: &HistoryEntry,
    source_path: &Path,
    dest_path: &Path,
    echo: Option<&EchoSuppressor>,
) -> Result<(), EngineError> {
    match entry.action_type {
        PlannedActionKind::Move | PlannedActionKind::Rename => {
            move_file_exact_no_collision(dest_path, source_path, echo)?;
            Ok(())
        }
        PlannedActionKind::Copy => {
            if let Some(suppressor) = echo {
                suppressor.record(dest_path);
            }
            trash::delete(dest_path).map_err(|err| EngineError::Trash {
                path: dest_path.to_path_buf(),
                message: err.to_string(),
            })?;
            Ok(())
        }
        PlannedActionKind::Trash => Err(EngineError::TrashRequiresManualRestore {
            id: entry.id.clone(),
            source_path: source_path.to_path_buf(),
        }),
    }
}
