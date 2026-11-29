#![deny(clippy::unwrap_used)]
#![deny(clippy::expect_used)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand, ValueEnum};
use keplerfile_core::{import_rules_json, DryRunReport, PlannedActionKind, RulesConfig};
use keplerfile_engine::{
    execute_folder_by_id_with_ai_on_disk, run_dry_run_with_ai_on_disk, undo_batch, undo_entry,
    AppDataPaths, BatchExecutionReport, HistoryFilter, HistoryStatus, HistoryStore, RetryPolicy,
    WindowsCredentialStore,
};
use serde::Serialize;

#[derive(Debug, Parser)]
#[command(
    name = "keplerfile-cli",
    version,
    about = "KeplerFile command-line rule validator, simulator, and runner"
)]
struct Cli {
    #[arg(long, global = true)]
    config: Option<PathBuf>,

    #[arg(long, global = true)]
    db: Option<PathBuf>,

    #[arg(long, global = true, default_value_t = 0)]
    utc_offset: i32,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    Validate {
        #[arg(long)]
        json: bool,
    },
    DryRun {
        #[arg(long)]
        folder: Option<String>,
        #[arg(long)]
        json: bool,
    },
    RunOnce {
        #[arg(long)]
        folder: Option<String>,
        #[arg(long)]
        json: bool,
    },
    History {
        #[arg(long, default_value_t = 25)]
        limit: usize,
        #[arg(long)]
        folder_id: Option<String>,
        #[arg(long)]
        rule_id: Option<String>,
        #[arg(long)]
        batch_id: Option<String>,
        #[arg(long)]
        status: Option<CliHistoryStatus>,
        #[arg(long)]
        action_type: Option<CliActionKind>,
        #[arg(long)]
        date_from: Option<i64>,
        #[arg(long)]
        date_to: Option<i64>,
        #[arg(long)]
        query: Option<String>,
        #[arg(long)]
        json: bool,
    },
    Undo(UndoArgs),
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum CliActionKind {
    Move,
    Copy,
    Rename,
    Trash,
}

impl From<CliActionKind> for PlannedActionKind {
    fn from(value: CliActionKind) -> Self {
        match value {
            CliActionKind::Move => Self::Move,
            CliActionKind::Copy => Self::Copy,
            CliActionKind::Rename => Self::Rename,
            CliActionKind::Trash => Self::Trash,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum CliHistoryStatus {
    Applied,
    Undone,
    ManualRecycleBin,
    Failed,
}

impl From<CliHistoryStatus> for HistoryStatus {
    fn from(value: CliHistoryStatus) -> Self {
        match value {
            CliHistoryStatus::Applied => Self::Applied,
            CliHistoryStatus::Undone => Self::Undone,
            CliHistoryStatus::ManualRecycleBin => Self::ManualRecycleBin,
            CliHistoryStatus::Failed => Self::Failed,
        }
    }
}

#[derive(Debug, Args)]
struct UndoArgs {
    #[arg(long, group = "undo_target", required_unless_present = "batch")]
    entry: Option<String>,
    #[arg(long, group = "undo_target", required_unless_present = "entry")]
    batch: Option<String>,
    #[arg(long)]
    json: bool,
}

#[derive(Debug, Serialize)]
struct ValidateOutput {
    valid: bool,
    schema_version: u32,
    watched_folders: usize,
    rules: usize,
    enabled_rules: usize,
    config_path: String,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run_cli(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run_cli(cli: Cli) -> Result<(), String> {
    let default_paths = AppDataPaths::resolve_default().ok();
    let config_path = match &cli.config {
        Some(path) => path.clone(),
        None => default_paths
            .as_ref()
            .map(|p| p.rules_path.clone())
            .ok_or_else(|| "could not determine default rules.json path".to_owned())?,
    };
    let db_path = match &cli.db {
        Some(path) => path.clone(),
        None => default_paths
            .as_ref()
            .map(|p| p.history_db_path.clone())
            .ok_or_else(|| "could not determine default history.db path".to_owned())?,
    };

    match cli.command {
        Commands::Validate { json } => handle_validate(&config_path, json),
        Commands::DryRun { folder, json } => {
            handle_dry_run(&config_path, folder.as_deref(), cli.utc_offset, json)
        }
        Commands::RunOnce { folder, json } => handle_run_once(
            &config_path,
            &db_path,
            folder.as_deref(),
            cli.utc_offset,
            json,
        ),
        Commands::History {
            limit,
            folder_id,
            rule_id,
            batch_id,
            status,
            action_type,
            date_from,
            date_to,
            query,
            json,
        } => handle_history(
            &db_path,
            HistoryFilter {
                folder_id,
                rule_id,
                batch_id,
                status: status.map(Into::into),
                action_type: action_type.map(Into::into),
                query,
                date_from,
                date_to,
                limit: Some(limit),
                offset: Some(0),
            },
            json,
        ),
        Commands::Undo(args) => handle_undo(&db_path, args),
    }
}

fn load_validated_config(config_path: &Path) -> Result<RulesConfig, String> {
    let raw = fs::read_to_string(config_path)
        .map_err(|err| format!("failed to read config '{}': {err}", config_path.display()))?;
    import_rules_json(&raw).map_err(|err| err.to_string())
}

fn resolve_target_folder_ids(
    config: &RulesConfig,
    selector: Option<&str>,
) -> Result<Vec<String>, String> {
    if let Some(target) = selector {
        let matched = config
            .watched_folders
            .iter()
            .find(|f| f.id == target || f.path == Path::new(target))
            .ok_or_else(|| format!("watched folder '{target}' not found in rules config"))?;
        return Ok(vec![matched.id.clone()]);
    }

    let ids: Vec<String> = config
        .watched_folders
        .iter()
        .filter(|f| f.enabled)
        .map(|f| f.id.clone())
        .collect();
    if ids.is_empty() {
        return Err("no enabled watched folders found in rules config".to_owned());
    }
    Ok(ids)
}

fn handle_validate(config_path: &Path, json: bool) -> Result<(), String> {
    let config = load_validated_config(config_path)?;
    let output = ValidateOutput {
        valid: true,
        schema_version: config.schema_version,
        watched_folders: config.watched_folders.len(),
        rules: config.rules.len(),
        enabled_rules: config.rules.iter().filter(|r| r.enabled).count(),
        config_path: config_path.to_string_lossy().into_owned(),
    };

    if json {
        let formatted = serde_json::to_string_pretty(&output).map_err(|err| err.to_string())?;
        println!("{formatted}");
    } else {
        println!(
            "Valid rules configuration (schema_version={}, folders={}, rules={} [{} enabled])",
            output.schema_version, output.watched_folders, output.rules, output.enabled_rules
        );
    }
    Ok(())
}

fn handle_dry_run(
    config_path: &Path,
    folder_selector: Option<&str>,
    utc_offset: i32,
    json: bool,
) -> Result<(), String> {
    let config = load_validated_config(config_path)?;
    let folder_ids = resolve_target_folder_ids(&config, folder_selector)?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|err| err.to_string())?;
    let secrets = WindowsCredentialStore::default();
    let mut reports = Vec::with_capacity(folder_ids.len());

    for id in &folder_ids {
        let report = runtime
            .block_on(run_dry_run_with_ai_on_disk(
                &config, id, utc_offset, &secrets,
            ))
            .map_err(|err| err.to_string())?;
        reports.push(report);
    }

    if json {
        let formatted = serde_json::to_string_pretty(&reports).map_err(|err| err.to_string())?;
        println!("{formatted}");
    } else {
        print_dry_run_table(&reports);
    }

    Ok(())
}

fn handle_run_once(
    config_path: &Path,
    db_path: &Path,
    folder_selector: Option<&str>,
    utc_offset: i32,
    json: bool,
) -> Result<(), String> {
    let config = load_validated_config(config_path)?;
    let folder_ids = resolve_target_folder_ids(&config, folder_selector)?;
    let history = HistoryStore::open(db_path).map_err(|err| err.to_string())?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|err| err.to_string())?;
    let secrets = WindowsCredentialStore::default();

    let mut reports: Vec<BatchExecutionReport> = Vec::with_capacity(folder_ids.len());
    for id in &folder_ids {
        let batch = runtime
            .block_on(execute_folder_by_id_with_ai_on_disk(
                &config,
                id,
                &history,
                None,
                RetryPolicy::default(),
                utc_offset,
                &secrets,
            ))
            .map_err(|err| err.to_string())?;
        reports.push(batch);
    }

    if json {
        let formatted = serde_json::to_string_pretty(&reports).map_err(|err| err.to_string())?;
        println!("{formatted}");
    } else {
        for batch in &reports {
            println!(
                "Batch {} completed: {} executed, {} locked skipped",
                batch.batch_id,
                batch.executed.len(),
                batch.locked_files.len()
            );
            for entry in &batch.executed {
                let dest = entry.dest_path.as_deref().unwrap_or("<recycle_bin>");
                println!(
                    "  [{:?}] {} | {} -> {}",
                    entry.action_type, entry.rule_name, entry.source_path, dest
                );
            }
        }
    }

    Ok(())
}

fn handle_history(db_path: &Path, filter: HistoryFilter, json: bool) -> Result<(), String> {
    let history = HistoryStore::open(db_path).map_err(|err| err.to_string())?;
    let entries = history
        .list_entries(&filter)
        .map_err(|err| err.to_string())?;

    if json {
        let formatted = serde_json::to_string_pretty(&entries).map_err(|err| err.to_string())?;
        println!("{formatted}");
        return Ok(());
    }

    if entries.is_empty() {
        println!("No history entries found.");
        return Ok(());
    }

    println!(
        "{:<36}  {:<36}  {:<8}  {:<18}  {:<36}  DESTINATION",
        "ID", "BATCH", "ACTION", "STATUS", "SOURCE"
    );
    for entry in &entries {
        let dest = entry.dest_path.as_deref().unwrap_or("<recycle_bin>");
        println!(
            "{:<36}  {:<36}  {:<8}  {:<18}  {:<36}  {}",
            entry.id,
            entry.batch_id,
            format_action_kind(entry.action_type),
            entry.status.as_str(),
            truncate_middle(&entry.source_path, 36),
            dest
        );
    }

    Ok(())
}

fn handle_undo(db_path: &Path, args: UndoArgs) -> Result<(), String> {
    let history = HistoryStore::open(db_path).map_err(|err| err.to_string())?;

    if let Some(entry_id) = args.entry {
        let entry = undo_entry(&history, &entry_id, None).map_err(|err| err.to_string())?;
        if args.json {
            let formatted = serde_json::to_string_pretty(&entry).map_err(|err| err.to_string())?;
            println!("{formatted}");
        } else {
            println!(
                "Reverted entry {} ({} <- {})",
                entry.id,
                entry.source_path,
                entry.dest_path.as_deref().unwrap_or("")
            );
        }
        return Ok(());
    }

    if let Some(batch_id) = args.batch {
        let report = undo_batch(&history, &batch_id, None).map_err(|err| err.to_string())?;
        if args.json {
            let formatted = serde_json::to_string_pretty(&report).map_err(|err| err.to_string())?;
            println!("{formatted}");
        } else {
            println!(
                "Reverted batch {}: {} actions undone, {} manual Recycle Bin entries",
                report.batch_id,
                report.reverted.len(),
                report.manual_recycle_bin.len()
            );
        }
        return Ok(());
    }

    Err("either --entry or --batch must be provided".to_owned())
}

fn print_dry_run_table(reports: &[DryRunReport]) {
    for report in reports {
        println!(
            "Folder: {} ({}) | scanned: {}, planned: {}, skipped: {}",
            report.folder_id,
            report.folder_path.display(),
            report.scanned_files,
            report.planned_actions.len(),
            report.skipped_files.len()
        );
        if report.planned_actions.is_empty() {
            println!("  No matching actions.");
            continue;
        }
        println!(
            "  {:<18}  {:<7}  {:<9}  {:<36}  DESTINATION",
            "RULE", "ACTION", "COLLISION", "SOURCE"
        );
        for action in &report.planned_actions {
            let dest = action
                .destination_path
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|| "<recycle_bin>".to_owned());
            let source_text = action.source_path.to_string_lossy();
            println!(
                "  {:<18}  {:<7}  {:<9}  {:<36}  {}",
                truncate_middle(&action.rule_name, 18),
                format_action_kind(action.action_kind),
                if action.collision_resolved {
                    "renamed"
                } else {
                    "clean"
                },
                truncate_middle(&source_text, 36),
                dest
            );
        }
    }
}

fn format_action_kind(kind: PlannedActionKind) -> &'static str {
    match kind {
        PlannedActionKind::Move => "move",
        PlannedActionKind::Copy => "copy",
        PlannedActionKind::Rename => "rename",
        PlannedActionKind::Trash => "trash",
    }
}

fn truncate_middle(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars || max_chars < 5 {
        return text.to_owned();
    }
    let prefix_len = (max_chars - 3) / 2;
    let suffix_len = max_chars - 3 - prefix_len;
    let prefix: String = text.chars().take(prefix_len).collect();
    let suffix: String = text
        .chars()
        .skip(count.saturating_sub(suffix_len))
        .collect();
    format!("{prefix}...{suffix}")
}
