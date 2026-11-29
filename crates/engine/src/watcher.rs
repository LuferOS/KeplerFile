use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use keplerfile_core::{
    is_ignored_temp_extension, plan_folder_with_ai_proposals, plan_folder_with_compiled,
    select_files_for_ai, validate_config, CompiledRuleset, DryRunReport, EffectiveOrganization,
    EvaluationContext, ExclusionMatcher, FileSnapshot, NormalizedWindowsPath, RulesConfig,
    SimulationOptions, WatchedFolder,
};
use notify::{
    event::{ModifyKind, RenameMode},
    EventKind, RecommendedWatcher, RecursiveMode,
};
use notify_debouncer_full::{
    new_debouncer, DebounceEventResult, DebouncedEvent, Debouncer, RecommendedCache,
};
use serde::{Deserialize, Serialize};
use tokio::sync::{broadcast, mpsc, oneshot};

use crate::ai::run_ai_pipeline;
use crate::content::supports_content_extraction;
use crate::echo::EchoSuppressor;
use crate::error::EngineError;
use crate::executor::{
    collect_existing_subfolders, execute_planned_actions_with_context,
    resolve_content_extract_options, BatchExecutionReport,
};
use crate::history::HistoryStore;
use crate::secrets::{SecretProvider, WindowsCredentialStore};
use crate::windows_fs::{
    current_unix_secs, probe_file_unlocked, scan_folder_snapshots_with_options, snapshot_file,
    snapshot_file_with_content, LockProbeResult, RetryPolicy,
};

const COMMAND_CHANNEL_CAPACITY: usize = 2048;
const EVENT_BROADCAST_CAPACITY: usize = 256;

#[derive(Debug, Clone)]
pub struct WatcherConfig {
    pub debounce_duration: Duration,
    pub echo_ttl: Duration,
    pub retry_policy: RetryPolicy,
    pub rescan_delay: Duration,
    pub scan_on_start: bool,
    pub utc_offset_secs: i32,
}

impl Default for WatcherConfig {
    fn default() -> Self {
        Self {
            debounce_duration: Duration::from_millis(400),
            echo_ttl: Duration::from_secs(3),
            retry_policy: RetryPolicy::default(),
            rescan_delay: Duration::from_millis(150),
            scan_on_start: true,
            utc_offset_secs: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EngineEvent {
    BatchExecuted(BatchExecutionReport),
    FileQueuedForRetry {
        path: String,
        attempt: u32,
        max_attempts: u32,
    },
    FileSkippedLocked {
        path: String,
        attempts: u32,
    },
    WatcherOverflowRecovered {
        folder_ids: Vec<String>,
        reason: String,
    },
    RescanCompleted {
        folder_id: String,
        actions_count: usize,
    },
    ConfigReloaded,
    PausedChanged {
        paused: bool,
    },
    NonFatalError {
        message: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EngineRuntimeStats {
    pub global_paused: bool,
    pub watched_folder_count: usize,
    pub active_rule_count: usize,
    pub overflow_recoveries: u64,
    pub suppressed_echo_entries: usize,
}

enum EngineCommand {
    DebouncedBatch(DebounceEventResult),
    RetryFile {
        folder_id: String,
        path: PathBuf,
        attempt: u32,
    },
    RunRescan {
        folder_id: String,
    },
    TriggerRescanAll {
        reply: oneshot::Sender<Result<(), EngineError>>,
    },
    TriggerRescanFolder {
        folder_id: String,
        reply: oneshot::Sender<Result<(), EngineError>>,
    },
    ReloadConfig {
        config: Box<RulesConfig>,
        reply: oneshot::Sender<Result<(), EngineError>>,
    },
    SetPaused {
        paused: bool,
        reply: oneshot::Sender<Result<(), EngineError>>,
    },
    GetStats {
        reply: oneshot::Sender<EngineRuntimeStats>,
    },
    Shutdown {
        reply: oneshot::Sender<()>,
    },
}

#[derive(Clone)]
pub struct WatcherHandle {
    cmd_tx: mpsc::Sender<EngineCommand>,
    event_tx: broadcast::Sender<EngineEvent>,
    echo: EchoSuppressor,
}

impl WatcherHandle {
    pub fn subscribe(&self) -> broadcast::Receiver<EngineEvent> {
        self.event_tx.subscribe()
    }

    pub fn echo_suppressor(&self) -> &EchoSuppressor {
        &self.echo
    }

    pub async fn reload_config(&self, config: RulesConfig) -> Result<(), EngineError> {
        let (reply, rx) = oneshot::channel();
        self.cmd_tx
            .send(EngineCommand::ReloadConfig {
                config: Box::new(config),
                reply,
            })
            .await
            .map_err(|_| EngineError::Watcher("watcher loop is not running".to_owned()))?;
        rx.await
            .map_err(|_| EngineError::Watcher("watcher dropped reload reply".to_owned()))?
    }

    pub async fn set_paused(&self, paused: bool) -> Result<(), EngineError> {
        let (reply, rx) = oneshot::channel();
        self.cmd_tx
            .send(EngineCommand::SetPaused { paused, reply })
            .await
            .map_err(|_| EngineError::Watcher("watcher loop is not running".to_owned()))?;
        rx.await
            .map_err(|_| EngineError::Watcher("watcher dropped pause reply".to_owned()))?
    }

    pub async fn trigger_rescan_all(&self) -> Result<(), EngineError> {
        let (reply, rx) = oneshot::channel();
        self.cmd_tx
            .send(EngineCommand::TriggerRescanAll { reply })
            .await
            .map_err(|_| EngineError::Watcher("watcher loop is not running".to_owned()))?;
        rx.await
            .map_err(|_| EngineError::Watcher("watcher dropped rescan reply".to_owned()))?
    }

    pub async fn trigger_rescan_folder(&self, folder_id: String) -> Result<(), EngineError> {
        let (reply, rx) = oneshot::channel();
        self.cmd_tx
            .send(EngineCommand::TriggerRescanFolder { folder_id, reply })
            .await
            .map_err(|_| EngineError::Watcher("watcher loop is not running".to_owned()))?;
        rx.await
            .map_err(|_| EngineError::Watcher("watcher dropped rescan reply".to_owned()))?
    }

    pub async fn stats(&self) -> Result<EngineRuntimeStats, EngineError> {
        let (reply, rx) = oneshot::channel();
        self.cmd_tx
            .send(EngineCommand::GetStats { reply })
            .await
            .map_err(|_| EngineError::Watcher("watcher loop is not running".to_owned()))?;
        rx.await
            .map_err(|_| EngineError::Watcher("watcher dropped stats reply".to_owned()))
    }

    pub fn inject_overflow_for_test(&self, message: &str) -> Result<(), EngineError> {
        let err = notify::Error::generic(message);
        self.cmd_tx
            .try_send(EngineCommand::DebouncedBatch(Err(vec![err])))
            .map_err(|send_err| EngineError::Watcher(send_err.to_string()))
    }

    pub async fn shutdown(&self) -> Result<(), EngineError> {
        let (reply, rx) = oneshot::channel();
        if self
            .cmd_tx
            .send(EngineCommand::Shutdown { reply })
            .await
            .is_ok()
        {
            let _ = rx.await;
        }
        Ok(())
    }
}

pub fn start_watcher_engine(
    initial_config: RulesConfig,
    history: HistoryStore,
    watcher_config: WatcherConfig,
) -> Result<WatcherHandle, EngineError> {
    validate_config(&initial_config)?;
    let compiled = CompiledRuleset::compile(&initial_config)?;

    let (cmd_tx, cmd_rx) = mpsc::channel(COMMAND_CHANNEL_CAPACITY);
    let (event_tx, _) = broadcast::channel(EVENT_BROADCAST_CAPACITY);
    let echo = EchoSuppressor::new(watcher_config.echo_ttl);
    let overflow_flag = Arc::new(AtomicBool::new(false));

    let callback_tx = cmd_tx.clone();
    let callback_overflow = Arc::clone(&overflow_flag);
    let mut debouncer = create_debouncer(
        watcher_config.debounce_duration,
        callback_tx,
        callback_overflow,
    )?;

    let mut active_watches: HashMap<String, (PathBuf, bool)> = HashMap::new();
    let watch_warnings = sync_watches(&mut debouncer, &initial_config, &mut active_watches);

    let state = WatcherActorState {
        config: initial_config,
        ruleset: compiled,
        history,
        secrets: Arc::new(WindowsCredentialStore::default()),
        echo: echo.clone(),
        watcher_config,
        debouncer: Some(debouncer),
        active_watches,
        pending_rescans: HashSet::new(),
        overflow_recoveries: 0,
        cmd_tx: cmd_tx.clone(),
        event_tx: event_tx.clone(),
        overflow_flag,
    };

    for warning in watch_warnings {
        let _ = event_tx.send(EngineEvent::NonFatalError { message: warning });
    }

    tokio::spawn(run_watcher_actor(state, cmd_rx));

    Ok(WatcherHandle {
        cmd_tx,
        event_tx,
        echo,
    })
}

struct WatcherActorState {
    config: RulesConfig,
    ruleset: CompiledRuleset,
    history: HistoryStore,
    secrets: Arc<dyn SecretProvider>,
    echo: EchoSuppressor,
    watcher_config: WatcherConfig,
    debouncer: Option<Debouncer<RecommendedWatcher, RecommendedCache>>,
    active_watches: HashMap<String, (PathBuf, bool)>,
    pending_rescans: HashSet<String>,
    overflow_recoveries: u64,
    cmd_tx: mpsc::Sender<EngineCommand>,
    event_tx: broadcast::Sender<EngineEvent>,
    overflow_flag: Arc<AtomicBool>,
}

async fn run_watcher_actor(
    mut state: WatcherActorState,
    mut cmd_rx: mpsc::Receiver<EngineCommand>,
) {
    if state.watcher_config.scan_on_start && !state.config.global_paused {
        let folder_ids: Vec<String> = state
            .config
            .watched_folders
            .iter()
            .filter(|f| f.enabled)
            .map(|f| f.id.clone())
            .collect();
        for folder_id in folder_ids {
            schedule_rescan(&mut state, folder_id, Duration::from_millis(10));
        }
    }

    while let Some(cmd) = cmd_rx.recv().await {
        if state.overflow_flag.swap(false, Ordering::SeqCst) {
            handle_overflow(&mut state, Vec::new(), "command channel capacity reached");
        }

        match cmd {
            EngineCommand::DebouncedBatch(result) => {
                handle_debounced_result(&mut state, result).await;
            }
            EngineCommand::RetryFile {
                folder_id,
                path,
                attempt,
            } => {
                process_candidate_file(&mut state, &folder_id, &path, attempt).await;
            }
            EngineCommand::RunRescan { folder_id } => {
                state.pending_rescans.remove(&folder_id);
                run_folder_rescan(&mut state, &folder_id).await;
            }
            EngineCommand::TriggerRescanAll { reply } => {
                let ids: Vec<String> = state
                    .config
                    .watched_folders
                    .iter()
                    .filter(|f| f.enabled)
                    .map(|f| f.id.clone())
                    .collect();
                for id in ids {
                    run_folder_rescan(&mut state, &id).await;
                }
                let _ = reply.send(Ok(()));
            }
            EngineCommand::TriggerRescanFolder { folder_id, reply } => {
                let res = if state
                    .config
                    .watched_folders
                    .iter()
                    .any(|f| f.id == folder_id)
                {
                    run_folder_rescan(&mut state, &folder_id).await;
                    Ok(())
                } else {
                    Err(EngineError::Config(format!(
                        "watched folder '{folder_id}' was not found"
                    )))
                };
                let _ = reply.send(res);
            }
            EngineCommand::ReloadConfig { config, reply } => {
                let outcome = apply_config_reload(&mut state, *config);
                let _ = reply.send(outcome);
            }
            EngineCommand::SetPaused { paused, reply } => {
                state.config.global_paused = paused;
                let _ = state.event_tx.send(EngineEvent::PausedChanged { paused });
                if !paused {
                    let ids: Vec<String> = state
                        .config
                        .watched_folders
                        .iter()
                        .filter(|f| f.enabled)
                        .map(|f| f.id.clone())
                        .collect();
                    for id in ids {
                        schedule_rescan(&mut state, id, Duration::from_millis(10));
                    }
                }
                let _ = reply.send(Ok(()));
            }
            EngineCommand::GetStats { reply } => {
                let stats = EngineRuntimeStats {
                    global_paused: state.config.global_paused,
                    watched_folder_count: state.config.watched_folders.len(),
                    active_rule_count: state.config.rules.iter().filter(|r| r.enabled).count(),
                    overflow_recoveries: state.overflow_recoveries,
                    suppressed_echo_entries: state.echo.active_count(),
                };
                let _ = reply.send(stats);
            }
            EngineCommand::Shutdown { reply } => {
                if let Some(debouncer) = state.debouncer.take() {
                    debouncer.stop();
                }
                let _ = reply.send(());
                break;
            }
        }
    }
}

async fn handle_debounced_result(state: &mut WatcherActorState, result: DebounceEventResult) {
    match result {
        Ok(events) => {
            if state.config.global_paused {
                return;
            }
            let mut candidate_paths: Vec<PathBuf> = Vec::new();
            let mut seen_norm: HashSet<NormalizedWindowsPath> = HashSet::new();

            for debounced in events {
                if debounced.event.need_rescan() {
                    let affected = folders_for_paths(state, &debounced.event.paths);
                    handle_overflow(state, affected, "notify event requested rescan");
                    continue;
                }

                for path in extract_actionable_paths(&debounced) {
                    if state.echo.should_suppress(&path) {
                        continue;
                    }
                    if is_ignored_temp_extension(&path) {
                        continue;
                    }
                    if let Ok(norm) = NormalizedWindowsPath::parse(&path) {
                        if !seen_norm.insert(norm) {
                            continue;
                        }
                    }
                    candidate_paths.push(path);
                }
            }

            let mut topic_rescan_folders: Vec<String> = Vec::new();
            for path in candidate_paths {
                if let Some(folder_id) = find_matching_folder_id(state, &path) {
                    if let Some(folder) = state
                        .config
                        .watched_folders
                        .iter()
                        .find(|f| f.id == folder_id && f.enabled)
                    {
                        if let Ok(matcher) =
                            ExclusionMatcher::compile(folder, &state.config.global_exclusions)
                        {
                            let rel = path.strip_prefix(&folder.path).ok();
                            if matcher.matches_file(&path, rel) {
                                continue;
                            }
                        }
                        let org =
                            EffectiveOrganization::resolve(&state.config.organization, folder);
                        if org.uses_topic_clustering() {
                            if !topic_rescan_folders.contains(&folder_id) {
                                topic_rescan_folders.push(folder_id);
                            }
                            continue;
                        }
                    }
                    process_candidate_file(state, &folder_id, &path, 1).await;
                }
            }

            for folder_id in topic_rescan_folders {
                run_folder_rescan(state, &folder_id).await;
            }
        }
        Err(errors) => {
            let mut affected_paths = Vec::new();
            let mut reasons = Vec::new();
            for err in errors {
                reasons.push(err.to_string());
                affected_paths.extend(err.paths);
            }
            let folder_ids = folders_for_paths(state, &affected_paths);
            let reason = if reasons.is_empty() {
                "watcher reported overflow or backend errors".to_owned()
            } else {
                reasons.join("; ")
            };
            handle_overflow(state, folder_ids, &reason);
        }
    }
}

async fn process_candidate_file(
    state: &mut WatcherActorState,
    folder_id: &str,
    path: &Path,
    attempt: u32,
) {
    if state.config.global_paused {
        return;
    }
    if attempt == 1 && state.echo.should_suppress(path) {
        return;
    }

    let Some(folder) = state
        .config
        .watched_folders
        .iter()
        .find(|f| f.id == folder_id && f.enabled)
        .cloned()
    else {
        return;
    };

    let extract_opts = resolve_content_extract_options(&state.config, &folder);

    if let Ok(matcher) = ExclusionMatcher::compile(&folder, &state.config.global_exclusions) {
        let rel = path.strip_prefix(&folder.path).ok();
        if matcher.matches_file(path, rel) {
            return;
        }
    }

    let org = EffectiveOrganization::resolve(&state.config.organization, &folder);
    if org.uses_topic_clustering() {
        run_folder_rescan(state, &folder.id).await;
        return;
    }

    let ai_live_enabled =
        org.uses_ai() && state.config.ai.enabled && state.config.ai.allow_auto_watcher_ai;
    let use_extract = (org.uses_smart_phase() || ai_live_enabled)
        && extract_opts.enabled
        && supports_content_extraction(path);
    let snapshot_res = if use_extract {
        snapshot_file_with_content(path, Some(&folder.path), Some(extract_opts))
    } else {
        snapshot_file(path, Some(&folder.path))
    };

    let Ok(Some(snapshot)) = snapshot_res else {
        return;
    };

    if snapshot.is_dir
        || snapshot.is_symlink
        || snapshot.is_reparse_point
        || is_ignored_temp_extension(&snapshot.path)
    {
        return;
    }

    if use_extract && snapshot.content_preview.is_none() {
        if let LockProbeResult::Locked = probe_file_unlocked(path) {
            queue_retry_for_file(state, folder_id, path, attempt);
            return;
        }
    }

    if ai_live_enabled {
        match probe_file_unlocked(path) {
            LockProbeResult::Unlocked => {}
            LockProbeResult::NotFound => return,
            LockProbeResult::Locked => {
                queue_retry_for_file(state, folder_id, path, attempt);
                return;
            }
            LockProbeResult::IoError(err) => {
                let _ = state.event_tx.send(EngineEvent::NonFatalError {
                    message: format!("lock probe failed for '{}': {err}", path.display()),
                });
                return;
            }
        }
    }

    let Some(plan) = plan_watcher_snapshots(
        state,
        &folder,
        std::slice::from_ref(&snapshot),
        ai_live_enabled,
    )
    .await
    else {
        return;
    };

    if plan.planned_actions.is_empty() {
        return;
    }

    match probe_file_unlocked(path) {
        LockProbeResult::Unlocked => {}
        LockProbeResult::NotFound => return,
        LockProbeResult::Locked => {
            queue_retry_for_file(state, folder_id, path, attempt);
            return;
        }
        LockProbeResult::IoError(err) => {
            let _ = state.event_tx.send(EngineEvent::NonFatalError {
                message: format!("lock probe failed for '{}': {err}", path.display()),
            });
            return;
        }
    }

    let immediate_policy = RetryPolicy {
        max_attempts: 1,
        base_delay: Duration::from_millis(1),
    };
    match execute_planned_actions_with_context(
        &plan.planned_actions,
        &folder.id,
        &folder.name,
        &state.history,
        Some(&state.echo),
        immediate_policy,
    )
    .await
    {
        Ok(report) => {
            if !report.executed.is_empty() {
                let _ = state.event_tx.send(EngineEvent::BatchExecuted(report));
            }
        }
        Err(err) => {
            let _ = state.event_tx.send(EngineEvent::NonFatalError {
                message: err.to_string(),
            });
        }
    }
}

async fn run_folder_rescan(state: &mut WatcherActorState, folder_id: &str) {
    if state.config.global_paused {
        return;
    }
    let Some(folder) = state
        .config
        .watched_folders
        .iter()
        .find(|f| f.id == folder_id && f.enabled)
        .cloned()
    else {
        return;
    };

    let folder_for_scan = folder.clone();
    let global_exclusions = state.config.global_exclusions.clone();
    let extract_opts = resolve_content_extract_options(&state.config, &folder);
    let scan_result = tokio::task::spawn_blocking(move || {
        scan_folder_snapshots_with_options(&folder_for_scan, &global_exclusions, extract_opts)
    })
    .await;
    let snapshots = match scan_result {
        Ok(Ok(list)) => list,
        Ok(Err(err)) => {
            let _ = state.event_tx.send(EngineEvent::NonFatalError {
                message: err.to_string(),
            });
            return;
        }
        Err(join_err) => {
            let _ = state.event_tx.send(EngineEvent::NonFatalError {
                message: join_err.to_string(),
            });
            return;
        }
    };

    let org = EffectiveOrganization::resolve(&state.config.organization, &folder);
    let ai_live_enabled =
        org.uses_ai() && state.config.ai.enabled && state.config.ai.allow_auto_watcher_ai;

    let Some(plan) = plan_watcher_snapshots(state, &folder, &snapshots, ai_live_enabled).await
    else {
        return;
    };

    let mut ready_actions = Vec::new();
    for action in plan.planned_actions {
        if state.echo.should_suppress(&action.source_path) {
            continue;
        }
        match probe_file_unlocked(&action.source_path) {
            LockProbeResult::Unlocked => ready_actions.push(action),
            LockProbeResult::NotFound => {}
            LockProbeResult::Locked => {
                let max_attempts = state.watcher_config.retry_policy.max_attempts.max(1);
                let delay = state.watcher_config.retry_policy.delay_for_attempt(1);
                let _ = state.event_tx.send(EngineEvent::FileQueuedForRetry {
                    path: action.source_path.to_string_lossy().into_owned(),
                    attempt: 1,
                    max_attempts,
                });
                let tx = state.cmd_tx.clone();
                let folder_id_owned = folder.id.clone();
                let path_owned = action.source_path.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(delay).await;
                    let _ = tx
                        .send(EngineCommand::RetryFile {
                            folder_id: folder_id_owned,
                            path: path_owned,
                            attempt: 2,
                        })
                        .await;
                });
            }
            LockProbeResult::IoError(err) => {
                let _ = state.event_tx.send(EngineEvent::NonFatalError {
                    message: format!(
                        "lock probe failed for '{}': {err}",
                        action.source_path.display()
                    ),
                });
            }
        }
    }

    let mut actions_count = 0usize;
    if !ready_actions.is_empty() {
        let immediate_policy = RetryPolicy {
            max_attempts: 1,
            base_delay: Duration::from_millis(1),
        };
        match execute_planned_actions_with_context(
            &ready_actions,
            &folder.id,
            &folder.name,
            &state.history,
            Some(&state.echo),
            immediate_policy,
        )
        .await
        {
            Ok(report) => {
                actions_count = report.executed.len();
                if actions_count > 0 {
                    let _ = state.event_tx.send(EngineEvent::BatchExecuted(report));
                }
            }
            Err(err) => {
                let _ = state.event_tx.send(EngineEvent::NonFatalError {
                    message: err.to_string(),
                });
            }
        }
    }

    let _ = state.event_tx.send(EngineEvent::RescanCompleted {
        folder_id: folder.id,
        actions_count,
    });
}

async fn plan_watcher_snapshots(
    state: &WatcherActorState,
    folder: &WatchedFolder,
    snapshots: &[FileSnapshot],
    ai_live_enabled: bool,
) -> Option<DryRunReport> {
    let context = EvaluationContext {
        now_unix_secs: current_unix_secs(),
        utc_offset_secs: state.watcher_config.utc_offset_secs,
    };

    if !ai_live_enabled {
        return match plan_folder_with_compiled(
            &state.config,
            &state.ruleset,
            folder,
            snapshots,
            &mut |p| p.exists(),
            context,
            SimulationOptions::live(),
        ) {
            Ok(report) => Some(report),
            Err(err) => {
                let _ = state.event_tx.send(EngineEvent::NonFatalError {
                    message: err.to_string(),
                });
                None
            }
        };
    }

    let candidates = match select_files_for_ai(
        &state.config,
        folder,
        snapshots,
        |p| p.exists(),
        context,
        SimulationOptions::live(),
    ) {
        Ok(list) => list,
        Err(err) => {
            let _ = state.event_tx.send(EngineEvent::NonFatalError {
                message: err.to_string(),
            });
            return None;
        }
    };

    let proposals = if candidates.is_empty() {
        Vec::new()
    } else {
        let folder_clone = folder.clone();
        let global_exclusions = state.config.global_exclusions.clone();
        let existing_subdirs = tokio::task::spawn_blocking(move || {
            collect_existing_subfolders(&folder_clone, &global_exclusions)
        })
        .await
        .unwrap_or_default();

        match run_ai_pipeline(
            &state.config,
            folder,
            &candidates,
            &existing_subdirs,
            state.secrets.as_ref(),
        )
        .await
        {
            Ok(items) => items,
            Err(err) => {
                let _ = state.event_tx.send(EngineEvent::NonFatalError {
                    message: err.to_string(),
                });
                Vec::new()
            }
        }
    };

    match plan_folder_with_ai_proposals(
        &state.config,
        folder,
        snapshots,
        &proposals,
        |p| p.exists(),
        context,
        SimulationOptions::live(),
    ) {
        Ok(report) => Some(report),
        Err(err) => {
            let _ = state.event_tx.send(EngineEvent::NonFatalError {
                message: err.to_string(),
            });
            None
        }
    }
}

fn handle_overflow(
    state: &mut WatcherActorState,
    mut affected_folder_ids: Vec<String>,
    reason: &str,
) {
    if affected_folder_ids.is_empty() {
        affected_folder_ids = state
            .config
            .watched_folders
            .iter()
            .filter(|f| f.enabled)
            .map(|f| f.id.clone())
            .collect();
    }

    state.overflow_recoveries = state.overflow_recoveries.saturating_add(1);
    let _ = state.event_tx.send(EngineEvent::WatcherOverflowRecovered {
        folder_ids: affected_folder_ids.clone(),
        reason: reason.to_owned(),
    });

    let delay = state.watcher_config.rescan_delay;
    for folder_id in affected_folder_ids {
        schedule_rescan(state, folder_id, delay);
    }
}

fn schedule_rescan(state: &mut WatcherActorState, folder_id: String, delay: Duration) {
    if !state.pending_rescans.insert(folder_id.clone()) {
        return;
    }
    let tx = state.cmd_tx.clone();
    tokio::spawn(async move {
        tokio::time::sleep(delay).await;
        let _ = tx.send(EngineCommand::RunRescan { folder_id }).await;
    });
}

fn apply_config_reload(
    state: &mut WatcherActorState,
    new_config: RulesConfig,
) -> Result<(), EngineError> {
    validate_config(&new_config)?;
    let new_ruleset = CompiledRuleset::compile(&new_config)?;

    if new_config.debounce_ms != state.config.debounce_ms {
        if let Some(old_debouncer) = state.debouncer.take() {
            old_debouncer.stop();
        }
        state.active_watches.clear();
        let next_duration = Duration::from_millis(new_config.debounce_ms.max(50));
        state.watcher_config.debounce_duration = next_duration;
        state.debouncer = Some(create_debouncer(
            next_duration,
            state.cmd_tx.clone(),
            Arc::clone(&state.overflow_flag),
        )?);
    }

    if let Some(debouncer) = state.debouncer.as_mut() {
        let warnings = sync_watches(debouncer, &new_config, &mut state.active_watches);
        for warning in warnings {
            let _ = state
                .event_tx
                .send(EngineEvent::NonFatalError { message: warning });
        }
    }

    state.config = new_config;
    state.ruleset = new_ruleset;
    let _ = state.event_tx.send(EngineEvent::ConfigReloaded);
    Ok(())
}

fn create_debouncer(
    debounce_duration: Duration,
    callback_tx: mpsc::Sender<EngineCommand>,
    callback_overflow: Arc<AtomicBool>,
) -> Result<Debouncer<RecommendedWatcher, RecommendedCache>, EngineError> {
    new_debouncer(
        debounce_duration,
        None,
        move |result: DebounceEventResult| {
            if callback_tx
                .try_send(EngineCommand::DebouncedBatch(result))
                .is_err()
            {
                callback_overflow.store(true, Ordering::SeqCst);
            }
        },
    )
    .map_err(|err| EngineError::Watcher(err.to_string()))
}

fn queue_retry_for_file(state: &WatcherActorState, folder_id: &str, path: &Path, attempt: u32) {
    let max_attempts = state.watcher_config.retry_policy.max_attempts.max(1);
    if attempt < max_attempts {
        let delay = state.watcher_config.retry_policy.delay_for_attempt(attempt);
        let _ = state.event_tx.send(EngineEvent::FileQueuedForRetry {
            path: path.to_string_lossy().into_owned(),
            attempt,
            max_attempts,
        });
        let tx = state.cmd_tx.clone();
        let folder_id_owned = folder_id.to_owned();
        let path_owned = path.to_path_buf();
        tokio::spawn(async move {
            tokio::time::sleep(delay).await;
            let _ = tx
                .send(EngineCommand::RetryFile {
                    folder_id: folder_id_owned,
                    path: path_owned,
                    attempt: attempt + 1,
                })
                .await;
        });
    } else {
        let _ = state.event_tx.send(EngineEvent::FileSkippedLocked {
            path: path.to_string_lossy().into_owned(),
            attempts: max_attempts,
        });
    }
}

fn sync_watches(
    debouncer: &mut Debouncer<RecommendedWatcher, RecommendedCache>,
    config: &RulesConfig,
    active_watches: &mut HashMap<String, (PathBuf, bool)>,
) -> Vec<String> {
    let mut warnings = Vec::new();
    let desired: HashMap<&str, &WatchedFolder> = config
        .watched_folders
        .iter()
        .filter(|f| f.enabled)
        .map(|f| (f.id.as_str(), f))
        .collect();

    let to_remove: Vec<(String, PathBuf)> = active_watches
        .iter()
        .filter_map(|(id, (path, recursive))| {
            let keep = desired
                .get(id.as_str())
                .is_some_and(|f| f.path == *path && f.recursive == *recursive);
            if keep {
                None
            } else {
                Some((id.clone(), path.clone()))
            }
        })
        .collect();

    for (id, path) in to_remove {
        active_watches.remove(&id);
        let still_needed = active_watches.values().any(|(p, _)| p == &path);
        if !still_needed {
            let _ = debouncer.unwatch(&path);
        }
    }

    for (id, folder) in desired {
        if active_watches.contains_key(id) {
            continue;
        }
        if !folder.path.exists() {
            warnings.push(format!(
                "watched folder '{}' does not exist on disk yet",
                folder.path.display()
            ));
            continue;
        }
        let mode = if folder.recursive {
            RecursiveMode::Recursive
        } else {
            RecursiveMode::NonRecursive
        };
        match debouncer.watch(&folder.path, mode) {
            Ok(()) => {
                active_watches.insert(id.to_owned(), (folder.path.clone(), folder.recursive));
            }
            Err(err) => {
                warnings.push(format!(
                    "failed to watch folder '{}': {err}",
                    folder.path.display()
                ));
            }
        }
    }

    warnings
}

fn extract_actionable_paths(debounced: &DebouncedEvent) -> Vec<PathBuf> {
    match &debounced.event.kind {
        EventKind::Create(_) => debounced.event.paths.clone(),
        EventKind::Modify(ModifyKind::Name(RenameMode::To | RenameMode::Any)) => {
            debounced.event.paths.clone()
        }
        EventKind::Modify(ModifyKind::Name(RenameMode::Both)) => {
            debounced.event.paths.last().cloned().into_iter().collect()
        }
        EventKind::Modify(ModifyKind::Data(_) | ModifyKind::Any) => debounced.event.paths.clone(),
        _ => Vec::new(),
    }
}

fn find_matching_folder_id(state: &WatcherActorState, file_path: &Path) -> Option<String> {
    let Ok(file_norm) = NormalizedWindowsPath::parse(file_path) else {
        return None;
    };
    let parent_norm = file_path
        .parent()
        .and_then(|p| NormalizedWindowsPath::parse(p).ok());

    let mut best_match: Option<(usize, String)> = None;
    for folder in &state.config.watched_folders {
        if !folder.enabled {
            continue;
        }
        let Ok(folder_norm) = NormalizedWindowsPath::parse(&folder.path) else {
            continue;
        };
        let matches = if folder.recursive {
            file_norm.is_descendant_of(&folder_norm)
        } else {
            parent_norm.as_ref() == Some(&folder_norm)
        };
        if matches {
            let depth = folder_norm.segments().len();
            if best_match
                .as_ref()
                .is_none_or(|(best_depth, _)| depth > *best_depth)
            {
                best_match = Some((depth, folder.id.clone()));
            }
        }
    }
    best_match.map(|(_, id)| id)
}

fn folders_for_paths(state: &WatcherActorState, paths: &[PathBuf]) -> Vec<String> {
    let mut ids = Vec::new();
    for path in paths {
        if let Some(id) = find_matching_folder_id(state, path) {
            if !ids.contains(&id) {
                ids.push(id);
            }
            continue;
        }
        if let Ok(path_norm) = NormalizedWindowsPath::parse(path) {
            for folder in &state.config.watched_folders {
                if !folder.enabled {
                    continue;
                }
                if let Ok(folder_norm) = NormalizedWindowsPath::parse(&folder.path) {
                    if path_norm == folder_norm && !ids.contains(&folder.id) {
                        ids.push(folder.id.clone());
                    }
                }
            }
        }
    }
    ids
}
