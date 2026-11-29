use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use keplerfile_core::{
    export_rules_json as core_export_rules_json, import_rules_json as core_import_rules_json,
    validate_config, validate_rule_save, AiSettings, AiSlot, DryRunReport, ExclusionEntry,
    ExclusionKind, Rule, RulesConfig,
};
use keplerfile_engine::{
    execute_folder_by_id_with_ai_on_disk, run_dry_run_with_ai_on_disk, save_rules_config,
    test_ai_connection as engine_test_ai_connection, undo_batch as engine_undo_batch,
    undo_entry as engine_undo_entry, AiKeyStatusDto, BatchExecutionReport, BatchUndoReport,
    HistoryEntry, HistoryFilter, RetryPolicy, SecretProvider, WindowsCredentialStore,
};
use serde::Serialize;
use tauri::{AppHandle, State};
use tauri_plugin_autostart::ManagerExt;

static EXCLUSION_ID_SEQ: AtomicU64 = AtomicU64::new(1);

fn next_exclusion_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let seq = EXCLUSION_ID_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("excl-{nanos}-{seq}")
}

use crate::error::IpcError;
use crate::lifecycle::{
    emit_if_window_open, update_tray_pause_label, HistoryUpdatedPayload, StatusChangedPayload,
    EVENT_HISTORY_UPDATED, EVENT_STATUS_CHANGED,
};
use crate::state::AppState;

#[derive(Debug, Clone, Serialize)]
pub struct AppStatusDto {
    pub global_paused: bool,
    pub watched_folder_count: usize,
    pub active_rule_count: usize,
    pub overflow_recoveries: u64,
    pub suppressed_echo_entries: usize,
    pub autostart_enabled: bool,
    pub data_dir: String,
    pub rules_path: String,
    pub history_db_path: String,
}

#[tauri::command]
pub async fn get_app_status(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<AppStatusDto, IpcError> {
    let stats = state.watcher.stats().await?;
    let autostart_enabled = app.autolaunch().is_enabled().unwrap_or(false);

    Ok(AppStatusDto {
        global_paused: stats.global_paused,
        watched_folder_count: stats.watched_folder_count,
        active_rule_count: stats.active_rule_count,
        overflow_recoveries: stats.overflow_recoveries,
        suppressed_echo_entries: stats.suppressed_echo_entries,
        autostart_enabled,
        data_dir: state.data_paths.data_dir.to_string_lossy().into_owned(),
        rules_path: state.data_paths.rules_path.to_string_lossy().into_owned(),
        history_db_path: state
            .data_paths
            .history_db_path
            .to_string_lossy()
            .into_owned(),
    })
}

#[tauri::command]
pub async fn consume_pending_open_dry_run(state: State<'_, AppState>) -> Result<bool, IpcError> {
    Ok(state.pending_open_dry_run.swap(false, Ordering::SeqCst))
}

#[tauri::command]
pub async fn get_config(state: State<'_, AppState>) -> Result<RulesConfig, IpcError> {
    let cfg = state.config.lock().await;
    Ok(cfg.clone())
}

#[tauri::command]
pub async fn save_config(
    app: AppHandle,
    state: State<'_, AppState>,
    config: RulesConfig,
) -> Result<RulesConfig, IpcError> {
    validate_config(&config)?;

    let mut cfg_guard = state.config.lock().await;
    save_rules_config(&state.data_paths.rules_path, &config)?;
    state.watcher.reload_config(config.clone()).await?;
    state.watcher.set_paused(config.global_paused).await?;
    *cfg_guard = config.clone();

    update_tray_pause_label(&state, config.global_paused);
    emit_if_window_open(
        &app,
        EVENT_STATUS_CHANGED,
        &StatusChangedPayload {
            global_paused: config.global_paused,
        },
    );

    Ok(config)
}

#[tauri::command]
pub async fn validate_rule(state: State<'_, AppState>, rule: Rule) -> Result<(), IpcError> {
    let cfg = state.config.lock().await;
    let _ = validate_rule_save(&cfg, rule)?;
    Ok(())
}

#[tauri::command]
pub async fn import_rules_json(
    app: AppHandle,
    state: State<'_, AppState>,
    json: String,
) -> Result<RulesConfig, IpcError> {
    let imported = core_import_rules_json(&json)?;
    save_config(app, state, imported).await
}

#[tauri::command]
pub async fn export_rules_json(state: State<'_, AppState>) -> Result<String, IpcError> {
    let cfg = state.config.lock().await;
    Ok(core_export_rules_json(&cfg)?)
}

#[tauri::command]
pub async fn import_rules_from_file(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
) -> Result<RulesConfig, IpcError> {
    let file_path = PathBuf::from(&path);
    let raw = tokio::task::spawn_blocking(move || fs::read_to_string(&file_path))
        .await
        .map_err(|err| IpcError::new("TASK_JOIN_ERROR", err.to_string()))?
        .map_err(|err| {
            IpcError::new(
                "IO_ERROR",
                format!("No se pudo leer el archivo '{path}': {err}"),
            )
        })?;
    let imported = core_import_rules_json(&raw)?;
    save_config(app, state, imported).await
}

#[tauri::command]
pub async fn export_rules_to_file(
    state: State<'_, AppState>,
    path: String,
) -> Result<(), IpcError> {
    let cfg = state.config.lock().await.clone();
    let target = PathBuf::from(&path);
    tokio::task::spawn_blocking(move || save_rules_config(&target, &cfg))
        .await
        .map_err(|err| IpcError::new("TASK_JOIN_ERROR", err.to_string()))??;
    Ok(())
}

#[tauri::command]
pub async fn set_watcher_paused(
    app: AppHandle,
    state: State<'_, AppState>,
    paused: bool,
) -> Result<bool, IpcError> {
    let mut cfg_guard = state.config.lock().await;
    state.watcher.set_paused(paused).await?;
    cfg_guard.global_paused = paused;
    save_rules_config(&state.data_paths.rules_path, &cfg_guard)?;
    update_tray_pause_label(&state, paused);
    emit_if_window_open(
        &app,
        EVENT_STATUS_CHANGED,
        &StatusChangedPayload {
            global_paused: paused,
        },
    );
    Ok(paused)
}

#[tauri::command]
pub async fn run_dry_run(
    state: State<'_, AppState>,
    folder_id: Option<String>,
) -> Result<Vec<DryRunReport>, IpcError> {
    let cfg = state.config.lock().await.clone();
    let target_ids: Vec<String> = match folder_id {
        Some(id) => vec![id],
        None => cfg
            .watched_folders
            .iter()
            .filter(|f| f.enabled)
            .map(|f| f.id.clone())
            .collect(),
    };

    let secrets = WindowsCredentialStore::default();
    let mut reports = Vec::with_capacity(target_ids.len());
    for id in &target_ids {
        reports.push(run_dry_run_with_ai_on_disk(&cfg, id, 0, &secrets).await?);
    }
    Ok(reports)
}

#[tauri::command]
pub async fn execute_folder_now(
    app: AppHandle,
    state: State<'_, AppState>,
    folder_id: String,
) -> Result<BatchExecutionReport, IpcError> {
    let cfg = state.config.lock().await.clone();
    if !cfg.watched_folders.iter().any(|f| f.id == folder_id) {
        return Err(IpcError::new(
            "FOLDER_NOT_FOUND",
            format!("watched folder '{folder_id}' was not found"),
        ));
    }

    let secrets = WindowsCredentialStore::default();
    let report = execute_folder_by_id_with_ai_on_disk(
        &cfg,
        &folder_id,
        &state.history,
        Some(state.watcher.echo_suppressor()),
        RetryPolicy::default(),
        0,
        &secrets,
    )
    .await?;

    emit_if_window_open(
        &app,
        EVENT_HISTORY_UPDATED,
        &HistoryUpdatedPayload {
            reason: "manual_execute".to_owned(),
        },
    );

    Ok(report)
}

#[tauri::command]
pub async fn set_ai_api_key(slot: AiSlot, api_key: String) -> Result<AiKeyStatusDto, IpcError> {
    tokio::task::spawn_blocking(move || {
        let secrets = WindowsCredentialStore::default();
        secrets.set_ai_api_key(slot, &api_key)?;
        Ok::<AiKeyStatusDto, IpcError>(secrets.get_ai_key_status(slot)?)
    })
    .await
    .map_err(|err| IpcError::new("TASK_JOIN_ERROR", err.to_string()))?
}

#[tauri::command]
pub async fn clear_ai_api_key(slot: AiSlot) -> Result<AiKeyStatusDto, IpcError> {
    tokio::task::spawn_blocking(move || {
        let secrets = WindowsCredentialStore::default();
        secrets.clear_ai_api_key(slot)?;
        Ok::<AiKeyStatusDto, IpcError>(secrets.get_ai_key_status(slot)?)
    })
    .await
    .map_err(|err| IpcError::new("TASK_JOIN_ERROR", err.to_string()))?
}

#[tauri::command]
pub async fn get_ai_key_status(slot: AiSlot) -> Result<AiKeyStatusDto, IpcError> {
    tokio::task::spawn_blocking(move || {
        let secrets = WindowsCredentialStore::default();
        Ok::<AiKeyStatusDto, IpcError>(secrets.get_ai_key_status(slot)?)
    })
    .await
    .map_err(|err| IpcError::new("TASK_JOIN_ERROR", err.to_string()))?
}

#[tauri::command]
pub async fn test_ai_connection(
    state: State<'_, AppState>,
    slot: AiSlot,
    ai_settings: Option<AiSettings>,
) -> Result<String, IpcError> {
    let effective_ai = match ai_settings {
        Some(settings) => settings,
        None => state.config.lock().await.ai.clone(),
    };
    let secrets = WindowsCredentialStore::default();
    Ok(engine_test_ai_connection(&effective_ai, slot, &secrets).await?)
}

#[tauri::command]
pub async fn add_folder_exclusion(
    app: AppHandle,
    state: State<'_, AppState>,
    folder_id: String,
    kind: ExclusionKind,
    pattern: String,
) -> Result<RulesConfig, IpcError> {
    let trimmed = pattern.trim().to_owned();
    let mut candidate_cfg = state.config.lock().await.clone();

    let folder = candidate_cfg
        .watched_folders
        .iter_mut()
        .find(|f| f.id == folder_id)
        .ok_or_else(|| {
            IpcError::new(
                "FOLDER_NOT_FOUND",
                format!("watched folder '{folder_id}' was not found"),
            )
        })?;

    let duplicate = folder
        .exclusions
        .iter()
        .any(|existing| existing.kind == kind && existing.pattern.eq_ignore_ascii_case(&trimmed));
    if duplicate {
        return Ok(candidate_cfg);
    }

    folder.exclusions.push(ExclusionEntry {
        id: next_exclusion_id(),
        kind,
        pattern: trimmed,
    });

    validate_config(&candidate_cfg)?;

    save_config(app, state, candidate_cfg).await
}

#[tauri::command]
pub async fn remove_folder_exclusion(
    app: AppHandle,
    state: State<'_, AppState>,
    folder_id: String,
    exclusion_id: String,
) -> Result<RulesConfig, IpcError> {
    let mut candidate_cfg = state.config.lock().await.clone();

    let folder = candidate_cfg
        .watched_folders
        .iter_mut()
        .find(|f| f.id == folder_id)
        .ok_or_else(|| {
            IpcError::new(
                "FOLDER_NOT_FOUND",
                format!("watched folder '{folder_id}' was not found"),
            )
        })?;

    let before = folder.exclusions.len();
    folder.exclusions.retain(|item| item.id != exclusion_id);
    if folder.exclusions.len() == before {
        return Err(IpcError::new(
            "EXCLUSION_NOT_FOUND",
            format!("exclusion '{exclusion_id}' was not found in folder '{folder_id}'"),
        ));
    }

    save_config(app, state, candidate_cfg).await
}

#[tauri::command]
pub async fn get_history(
    state: State<'_, AppState>,
    filter: Option<HistoryFilter>,
) -> Result<Vec<HistoryEntry>, IpcError> {
    let history = state.history.clone();
    let active_filter = filter.unwrap_or_default();
    tokio::task::spawn_blocking(move || Ok(history.list_entries(&active_filter)?))
        .await
        .map_err(|err| IpcError::new("TASK_JOIN_ERROR", err.to_string()))?
}

#[tauri::command]
pub async fn undo_entry(
    app: AppHandle,
    state: State<'_, AppState>,
    entry_id: String,
) -> Result<HistoryEntry, IpcError> {
    let history = state.history.clone();
    let echo = state.watcher.echo_suppressor().clone();
    let result = tokio::task::spawn_blocking(move || {
        Ok::<HistoryEntry, IpcError>(engine_undo_entry(&history, &entry_id, Some(&echo))?)
    })
    .await
    .map_err(|err| IpcError::new("TASK_JOIN_ERROR", err.to_string()))??;

    emit_if_window_open(
        &app,
        EVENT_HISTORY_UPDATED,
        &HistoryUpdatedPayload {
            reason: "undo_entry".to_owned(),
        },
    );
    Ok(result)
}

#[tauri::command]
pub async fn undo_batch(
    app: AppHandle,
    state: State<'_, AppState>,
    batch_id: String,
) -> Result<BatchUndoReport, IpcError> {
    let history = state.history.clone();
    let echo = state.watcher.echo_suppressor().clone();
    let result = tokio::task::spawn_blocking(move || {
        Ok::<BatchUndoReport, IpcError>(engine_undo_batch(&history, &batch_id, Some(&echo))?)
    })
    .await
    .map_err(|err| IpcError::new("TASK_JOIN_ERROR", err.to_string()))??;

    emit_if_window_open(
        &app,
        EVENT_HISTORY_UPDATED,
        &HistoryUpdatedPayload {
            reason: "undo_batch".to_owned(),
        },
    );
    Ok(result)
}

#[tauri::command]
pub async fn get_autostart_enabled(app: AppHandle) -> Result<bool, IpcError> {
    app.autolaunch()
        .is_enabled()
        .map_err(|err| IpcError::new("AUTOSTART_ERROR", err.to_string()))
}

#[tauri::command]
pub async fn set_autostart_enabled(app: AppHandle, enabled: bool) -> Result<bool, IpcError> {
    let manager = app.autolaunch();
    if enabled {
        manager
            .enable()
            .map_err(|err| IpcError::new("AUTOSTART_ERROR", err.to_string()))?;
    } else {
        manager
            .disable()
            .map_err(|err| IpcError::new("AUTOSTART_ERROR", err.to_string()))?;
    }
    manager
        .is_enabled()
        .map_err(|err| IpcError::new("AUTOSTART_ERROR", err.to_string()))
}

fn prepare_explorer_target(raw_path: &str) -> Result<PathBuf, IpcError> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return Err(IpcError::new(
            "INVALID_PATH",
            "La ruta solicitada está vacía.",
        ));
    }
    if trimmed.chars().any(|c| (c as u32) < 32 || c == '"') {
        return Err(IpcError::new(
            "INVALID_PATH",
            "La ruta contiene caracteres no permitidos.",
        ));
    }
    let target = PathBuf::from(trimmed);
    if !target.is_absolute() {
        return Err(IpcError::new("INVALID_PATH", "La ruta debe ser absoluta."));
    }
    if !target.exists() {
        return Err(IpcError::new(
            "PATH_NOT_FOUND",
            format!("La ruta no existe en disco: {trimmed}"),
        ));
    }
    Ok(target)
}

fn build_explorer_select_raw_arg(target: &Path) -> String {
    format!("/select,\"{}\"", target.to_string_lossy())
}

fn spawn_windows_explorer(target: &Path, select_file: bool) -> Result<(), IpcError> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;

        let mut cmd = Command::new("explorer.exe");
        if select_file && target.is_file() {
            cmd.raw_arg(build_explorer_select_raw_arg(target));
        } else {
            cmd.arg(target);
        }
        cmd.spawn().map_err(|err| {
            IpcError::new(
                "EXPLORER_LAUNCH_ERROR",
                format!("No se pudo abrir el Explorador de Windows: {err}"),
            )
        })?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = (target, select_file);
        Err(IpcError::new(
            "UNSUPPORTED_PLATFORM",
            "Abrir en Explorador de Windows solo está disponible en Windows.",
        ))
    }
}

#[tauri::command]
pub async fn reveal_in_explorer(path: String) -> Result<(), IpcError> {
    let target = prepare_explorer_target(&path)?;
    spawn_windows_explorer(&target, true)
}

#[tauri::command]
pub async fn open_data_dir(state: State<'_, AppState>) -> Result<(), IpcError> {
    let data_dir = state.data_paths.data_dir.clone();
    fs::create_dir_all(&data_dir).map_err(|err| {
        IpcError::new(
            "IO_ERROR",
            format!("No se pudo preparar la carpeta de datos: {err}"),
        )
    })?;
    let target = prepare_explorer_target(&data_dir.to_string_lossy())?;
    spawn_windows_explorer(&target, false)
}

const ALLOWED_EXTERNAL_URLS: [&str; 4] = [
    "https://github.com/LuferOS",
    "https://github.com/LuferOS/KeplerFile",
    "https://github.com/LuferOS/KeplerFile/issues",
    "https://wa.me/573118353868",
];

fn validate_external_url(raw_url: &str) -> Result<&'static str, IpcError> {
    let trimmed = raw_url.trim();
    ALLOWED_EXTERNAL_URLS
        .iter()
        .copied()
        .find(|allowed| *allowed == trimmed)
        .ok_or_else(|| {
            IpcError::new(
                "URL_NOT_ALLOWED",
                "La URL externa solicitada no está autorizada en la lista blanca de KeplerFile.",
            )
        })
}

#[tauri::command]
pub async fn open_external_url(url: String) -> Result<(), IpcError> {
    let safe_url = validate_external_url(&url)?;

    #[cfg(windows)]
    {
        Command::new("explorer.exe")
            .arg(safe_url)
            .spawn()
            .map_err(|err| {
                IpcError::new(
                    "EXTERNAL_URL_ERROR",
                    format!("No se pudo abrir el enlace en el navegador predeterminado: {err}"),
                )
            })?;
        Ok(())
    }

    #[cfg(not(windows))]
    {
        let _ = safe_url;
        Err(IpcError::new(
            "UNSUPPORTED_PLATFORM",
            "Abrir enlaces externos del navegador solo está disponible en Windows.",
        ))
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use keplerfile_core::{
        import_rules_json, AiPipelineMode, AiProviderConfig, AiProviderKind, AiSettings, AiSlot,
        CombinedPipeline, ComparisonOperator, Condition, DateCriterion, DateFormatOption,
        DryRunReport, ExclusionEntry, ExclusionKind, MatchMode, OrganizationMode,
        OrganizationSettings, PlannedAction, PlannedActionKind, Rule, RuleAction, RulesConfig,
        SizeUnit, SkipReason, SkippedFile, TextOperator, TopicFallbackStrategy, WatchedFolder,
        CURRENT_SCHEMA_VERSION,
    };
    use keplerfile_engine::{
        AiKeyStatusDto, BatchExecutionReport, BatchUndoReport, HistoryEntry, HistoryFilter,
        HistoryStatus, LockedFileSkipped,
    };

    use super::{
        build_explorer_select_raw_arg, prepare_explorer_target, validate_external_url, AppStatusDto,
    };
    use crate::error::IpcError;
    use crate::lifecycle::{HistoryUpdatedPayload, StatusChangedPayload};
    use crate::updater::{UpdateCheckResultDto, UpdateProgressPayload};

    #[test]
    fn ipc_dtos_and_enums_match_expected_json_contract() -> Result<(), Box<dyn std::error::Error>> {
        let status = AppStatusDto {
            global_paused: false,
            watched_folder_count: 2,
            active_rule_count: 3,
            overflow_recoveries: 1,
            suppressed_echo_entries: 0,
            autostart_enabled: true,
            data_dir: r"C:\Users\Alice\AppData\Roaming\KeplerFile".to_owned(),
            rules_path: r"C:\Users\Alice\AppData\Roaming\KeplerFile\rules.json".to_owned(),
            history_db_path: r"C:\Users\Alice\AppData\Roaming\KeplerFile\history.db".to_owned(),
        };
        let status_json: serde_json::Value = serde_json::to_value(&status)?;
        assert_eq!(status_json["global_paused"], false);
        assert_eq!(status_json["watched_folder_count"], 2);
        assert_eq!(status_json["autostart_enabled"], true);

        let err_json: serde_json::Value =
            serde_json::to_value(IpcError::new("RULE_CYCLE_DETECTED", "cycle found"))?;
        assert_eq!(err_json["code"], "RULE_CYCLE_DETECTED");
        assert_eq!(err_json["message"], "cycle found");

        let status_evt: serde_json::Value = serde_json::to_value(StatusChangedPayload {
            global_paused: true,
        })?;
        assert_eq!(status_evt["global_paused"], true);

        let history_evt: serde_json::Value = serde_json::to_value(HistoryUpdatedPayload {
            reason: "engine_batch".to_owned(),
        })?;
        assert_eq!(history_evt["reason"], "engine_batch");

        let config = RulesConfig {
            schema_version: CURRENT_SCHEMA_VERSION,
            global_paused: false,
            watched_folders: vec![WatchedFolder {
                id: "f1".to_owned(),
                name: "Inbox".to_owned(),
                path: PathBuf::from(r"D:\Inbox"),
                enabled: true,
                recursive: false,
                exclusions: vec![ExclusionEntry {
                    id: "ex1".to_owned(),
                    kind: ExclusionKind::File,
                    pattern: "keep.pdf".to_owned(),
                }],
                organization_override: None,
            }],
            rules: vec![Rule {
                id: "r1".to_owned(),
                name: "All Conditions".to_owned(),
                enabled: true,
                folder_ids: vec!["f1".to_owned()],
                priority: 1,
                match_mode: MatchMode::And,
                conditions: vec![
                    Condition::Extension {
                        values: vec!["pdf".to_owned()],
                        negate: false,
                    },
                    Condition::NameText {
                        operator: TextOperator::Contains,
                        value: "factura".to_owned(),
                        case_sensitive: false,
                        negate: false,
                    },
                    Condition::Glob {
                        pattern: "*.pdf".to_owned(),
                        case_sensitive: false,
                        negate: false,
                    },
                    Condition::Regex {
                        pattern: r"^INV-\d+\.pdf$".to_owned(),
                        case_sensitive: true,
                        negate: false,
                    },
                    Condition::Size {
                        operator: ComparisonOperator::GreaterThan,
                        value: 5,
                        unit: SizeUnit::Megabytes,
                    },
                    Condition::AgeDays {
                        operator: ComparisonOperator::GreaterOrEqual,
                        days: 7,
                    },
                ],
                action: RuleAction::Move {
                    destination_dir: PathBuf::from(r"D:\Sorted\{year}"),
                    rename_template: Some("{year}_{name}.{ext}".to_owned()),
                },
                stop_on_match: true,
            }],
            global_exclusions: vec![ExclusionEntry {
                id: "gx1".to_owned(),
                kind: ExclusionKind::Glob,
                pattern: "*.bak".to_owned(),
            }],
            organization: OrganizationSettings {
                mode: OrganizationMode::Combined,
                combined_pipeline: CombinedPipeline::ManualThenTopic,
                enable_content_scan: true,
                max_content_scan_mb: 15,
                date_format: DateFormatOption::YearSlashMonth,
                date_criterion: DateCriterion::Modified,
                min_topic_group_size: 2,
                topic_fallback: TopicFallbackStrategy::FallbackCategory,
                ..OrganizationSettings::default()
            },
            ai: AiSettings {
                enabled: true,
                pipeline_mode: AiPipelineMode::DualStage,
                primary_provider: AiProviderConfig {
                    provider_kind: AiProviderKind::OpenAiCompatible,
                    base_url: "http://127.0.0.1:11434/v1".to_owned(),
                    model: "qwen2.5:7b".to_owned(),
                    custom_instructions: "Analizar".to_owned(),
                },
                secondary_provider: Some(AiProviderConfig {
                    provider_kind: AiProviderKind::Gemini,
                    base_url: "https://generativelanguage.googleapis.com".to_owned(),
                    model: "gemini-2.5-flash".to_owned(),
                    custom_instructions: "Organizar".to_owned(),
                }),
                send_document_content: true,
                max_chars_per_file: 2000,
                max_files_per_batch: 25,
                allow_auto_watcher_ai: false,
                timeout_secs: 45,
            },
            ignored_update_version: Some("1.2.1".to_owned()),
            debounce_ms: 400,
            confirm_before_apply: true,
        };

        let serialized_cfg = serde_json::to_string(&config)?;
        let deserialized_cfg: RulesConfig = serde_json::from_str(&serialized_cfg)?;
        assert_eq!(deserialized_cfg, config);
        let cfg_value: serde_json::Value = serde_json::to_value(&config)?;
        assert_eq!(cfg_value["rules"][0]["match_mode"], "AND");
        assert_eq!(cfg_value["rules"][0]["conditions"][0]["type"], "extension");
        assert_eq!(cfg_value["rules"][0]["conditions"][1]["type"], "name_text");
        assert_eq!(cfg_value["rules"][0]["conditions"][2]["type"], "glob");
        assert_eq!(cfg_value["rules"][0]["conditions"][3]["type"], "regex");
        assert_eq!(cfg_value["rules"][0]["conditions"][4]["type"], "size");
        assert_eq!(cfg_value["rules"][0]["conditions"][5]["type"], "age_days");
        assert_eq!(cfg_value["rules"][0]["action"]["type"], "move");
        assert_eq!(cfg_value["organization"]["mode"], "combined");
        assert_eq!(
            cfg_value["organization"]["combined_pipeline"],
            "manual_then_topic"
        );
        assert_eq!(cfg_value["organization"]["date_format"], "YYYY/MM");
        assert_eq!(cfg_value["ai"]["pipeline_mode"], "dual_stage");
        assert_eq!(
            cfg_value["ai"]["primary_provider"]["provider_kind"],
            "open_ai_compatible"
        );
        assert_eq!(cfg_value["ignored_update_version"], "1.2.1");

        let v1_migrated = import_rules_json(
            r#"{"schema_version":1,"global_paused":false,"watched_folders":[],"rules":[]}"#,
        )?;
        assert_eq!(v1_migrated.schema_version, CURRENT_SCHEMA_VERSION);
        let v2_migrated = import_rules_json(
            r#"{"schema_version":2,"global_paused":false,"watched_folders":[],"rules":[]}"#,
        )?;
        assert_eq!(v2_migrated.schema_version, CURRENT_SCHEMA_VERSION);

        let slot_val = serde_json::to_value(AiSlot::Secondary)?;
        assert_eq!(slot_val, "secondary");
        let key_status_val = serde_json::to_value(AiKeyStatusDto {
            slot: AiSlot::Primary,
            has_api_key: true,
            masked_hint: Some("AIz••••9876".to_owned()),
        })?;
        assert_eq!(key_status_val["slot"], "primary");
        assert_eq!(key_status_val["has_api_key"], true);

        let update_dto_val = serde_json::to_value(UpdateCheckResultDto {
            available: true,
            current_version: "1.2.0".to_owned(),
            version: Some("1.2.1".to_owned()),
            notes: Some("Notas".to_owned()),
            pub_date: None,
            ignored: false,
        })?;
        assert_eq!(update_dto_val["available"], true);
        let progress_val = serde_json::to_value(UpdateProgressPayload {
            stage: "downloading".to_owned(),
            downloaded_bytes: 512,
            total_bytes: Some(1024),
        })?;
        assert_eq!(progress_val["stage"], "downloading");

        let dry_report = DryRunReport {
            folder_id: "f1".to_owned(),
            folder_path: PathBuf::from(r"D:\Inbox"),
            scanned_files: 2,
            planned_actions: vec![PlannedAction {
                rule_id: "r1".to_owned(),
                rule_name: "All Conditions".to_owned(),
                action_kind: PlannedActionKind::Move,
                source_path: PathBuf::from(r"D:\Inbox\a.pdf"),
                destination_path: Some(PathBuf::from(r"D:\Sorted\2026\2026_a (1).pdf")),
                intended_destination_path: Some(PathBuf::from(r"D:\Sorted\2026\2026_a.pdf")),
                collision_resolved: true,
                file_size: 1024,
                reason_label: Some("Categoría: Finanzas y Facturas".to_owned()),
            }],
            skipped_files: vec![SkippedFile {
                path: PathBuf::from(r"D:\Inbox\b.crdownload"),
                reason: SkipReason::TempDownloadExtension,
            }],
        };
        let dry_json: serde_json::Value = serde_json::to_value(&dry_report)?;
        assert_eq!(dry_json["planned_actions"][0]["action_kind"], "move");
        assert_eq!(
            dry_json["skipped_files"][0]["reason"]["reason"],
            "temp_download_extension"
        );

        let filter: HistoryFilter = serde_json::from_str(
            r#"{"folder_id":"f1","status":"manual_recycle_bin","query":"pdf","date_from":100,"date_to":3000,"limit":50,"offset":0}"#,
        )?;
        assert_eq!(filter.status, Some(HistoryStatus::ManualRecycleBin));
        assert_eq!(filter.folder_id.as_deref(), Some("f1"));

        let entry = HistoryEntry {
            id: "id1".to_owned(),
            batch_id: "b1".to_owned(),
            folder_id: "f1".to_owned(),
            folder_name: "Inbox".to_owned(),
            rule_id: "r1".to_owned(),
            rule_name: "Rule".to_owned(),
            strategy_label: "Tema: Astronomía".to_owned(),
            action_type: PlannedActionKind::Trash,
            source_path: r"D:\Inbox\old.tmp".to_owned(),
            dest_path: None,
            file_size: 64,
            modified_at: 1000,
            timestamp: 2000,
            status: HistoryStatus::ManualRecycleBin,
        };
        let batch_exec = BatchExecutionReport {
            batch_id: "b1".to_owned(),
            executed: vec![entry.clone()],
            locked_files: vec![LockedFileSkipped {
                path: PathBuf::from(r"D:\Inbox\lock.pdf"),
                attempts: 5,
            }],
        };
        let batch_undo = BatchUndoReport {
            batch_id: "b1".to_owned(),
            reverted: Vec::new(),
            manual_recycle_bin: vec![entry],
        };
        let exec_val: serde_json::Value = serde_json::to_value(&batch_exec)?;
        let undo_val: serde_json::Value = serde_json::to_value(&batch_undo)?;
        assert_eq!(exec_val["executed"][0]["status"], "manual_recycle_bin");
        assert_eq!(exec_val["executed"][0]["folder_name"], "Inbox");
        assert_eq!(
            exec_val["executed"][0]["strategy_label"],
            "Tema: Astronomía"
        );
        assert_eq!(undo_val["manual_recycle_bin"][0]["action_type"], "trash");

        assert!(prepare_explorer_target("").is_err());
        assert!(prepare_explorer_target("relative\\path.txt").is_err());
        assert!(prepare_explorer_target("C:\\bad\"quote").is_err());
        assert!(prepare_explorer_target("Z:\\definitely_missing_kepler_path_999").is_err());

        let space_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("..")
            .join("target")
            .join("test_sandbox")
            .join("kepler explorer space dir");
        std::fs::create_dir_all(&space_dir)?;
        let space_file = space_dir.join("Factura Enero (2026) #1.pdf");
        std::fs::write(&space_file, b"ok")?;
        let prepared =
            prepare_explorer_target(&space_file.to_string_lossy()).map_err(|err| err.message)?;
        assert_eq!(
            build_explorer_select_raw_arg(&prepared),
            format!("/select,\"{}\"", prepared.to_string_lossy())
        );

        assert_eq!(
            validate_external_url("https://github.com/LuferOS").map_err(|e| e.code),
            Ok("https://github.com/LuferOS")
        );
        assert_eq!(
            validate_external_url("https://github.com/LuferOS/KeplerFile").map_err(|e| e.code),
            Ok("https://github.com/LuferOS/KeplerFile")
        );
        assert_eq!(
            validate_external_url("https://github.com/LuferOS/KeplerFile/issues")
                .map_err(|e| e.code),
            Ok("https://github.com/LuferOS/KeplerFile/issues")
        );
        assert_eq!(
            validate_external_url("https://wa.me/573118353868").map_err(|e| e.code),
            Ok("https://wa.me/573118353868")
        );
        assert_eq!(
            validate_external_url("https://evil.example.com")
                .err()
                .map(|e| e.code),
            Some("URL_NOT_ALLOWED".to_owned())
        );
        assert_eq!(
            validate_external_url("http://github.com/LuferOS")
                .err()
                .map(|e| e.code),
            Some("URL_NOT_ALLOWED".to_owned())
        );
        assert_eq!(
            validate_external_url("https://github.com/LuferOS/KeplerFile?foo=bar")
                .err()
                .map(|e| e.code),
            Some("URL_NOT_ALLOWED".to_owned())
        );
        assert_eq!(
            validate_external_url("javascript:alert(1)")
                .err()
                .map(|e| e.code),
            Some("URL_NOT_ALLOWED".to_owned())
        );

        Ok(())
    }
}
