#![deny(clippy::unwrap_used)]
#![deny(clippy::expect_used)]

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use keplerfile_core::{
    AiPipelineMode, AiProviderConfig, AiProviderKind, AiSettings, AiSlot, ComparisonOperator,
    Condition, DateFormatOption, ExclusionEntry, ExclusionKind, MatchMode, OrganizationMode,
    OrganizationSettings, PlannedActionKind, Rule, RuleAction, RulesConfig, SizeUnit, SkipReason,
    WatchedFolder, CURRENT_SCHEMA_VERSION,
};
use keplerfile_engine::{
    execute_folder_by_id_with_ai_on_disk, execute_folder_once, extract_file_content_preview,
    load_or_init_rules_config, probe_file_unlocked, run_dry_run_on_disk,
    run_dry_run_with_ai_on_disk, save_rules_config, scan_folder_snapshots,
    scan_folder_snapshots_with_options, start_watcher_engine, test_ai_connection, undo_batch,
    undo_entry, wait_until_unlocked, AppDataPaths, ContentExtractOptions, EchoSuppressor,
    EngineError, EngineEvent, HistoryFilter, HistoryStatus, HistoryStore, InMemorySecretStore,
    LockProbeResult, RetryPolicy, SecretProvider, UnlockOutcome, WatcherConfig,
};
use serde_json::{json, Value};
use tempfile::{Builder, TempDir};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

fn create_sandbox_tempdir() -> Result<TempDir, Box<dyn std::error::Error>> {
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("target")
        .join("test_sandbox");
    fs::create_dir_all(&base)?;
    Ok(Builder::new().prefix("kf_engine_").tempdir_in(base)?)
}

fn make_folder(id: &str, path: &Path, recursive: bool) -> WatchedFolder {
    WatchedFolder {
        id: id.to_owned(),
        name: id.to_owned(),
        path: path.to_path_buf(),
        enabled: true,
        recursive,
        exclusions: Vec::new(),
        organization_override: None,
    }
}

fn make_cfg(watched_folders: Vec<WatchedFolder>, rules: Vec<Rule>) -> RulesConfig {
    RulesConfig {
        watched_folders,
        rules,
        ..RulesConfig::default()
    }
}

fn create_test_docx(path: &Path, paragraph_text: &str) -> Result<(), Box<dyn std::error::Error>> {
    let file = fs::File::create(path)?;
    let mut writer = ZipWriter::new(file);
    writer.start_file("word/document.xml", SimpleFileOptions::default())?;
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:body><w:p><w:r><w:t>{paragraph_text}</w:t></w:r></w:p></w:body></w:document>"
    );
    writer.write_all(xml.as_bytes())?;
    writer.finish()?;
    Ok(())
}

fn make_rule(id: &str, priority: u32, conditions: Vec<Condition>, action: RuleAction) -> Rule {
    Rule {
        id: id.to_owned(),
        name: format!("Rule {id}"),
        enabled: true,
        folder_ids: Vec::new(),
        priority,
        match_mode: MatchMode::And,
        conditions,
        action,
        stop_on_match: true,
    }
}

async fn recv_until<F>(
    rx: &mut tokio::sync::broadcast::Receiver<EngineEvent>,
    timeout: Duration,
    mut predicate: F,
) -> Option<EngineEvent>
where
    F: FnMut(&EngineEvent) -> bool,
{
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        let now = tokio::time::Instant::now();
        if now >= deadline {
            return None;
        }
        let remaining = deadline - now;
        match tokio::time::timeout(remaining, rx.recv()).await {
            Ok(Ok(evt)) => {
                if predicate(&evt) {
                    return Some(evt);
                }
            }
            Ok(Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) => continue,
            Ok(Err(_)) | Err(_) => return None,
        }
    }
}

#[test]
fn sqlite_wal_pragmas_migrations_and_filtering() -> Result<(), Box<dyn std::error::Error>> {
    let tmp = create_sandbox_tempdir()?;
    let db_path = tmp.path().join("data").join("history.db");
    let store = HistoryStore::open(&db_path)?;

    assert_eq!(store.schema_version()?, 2);
    assert_eq!(store.journal_mode()?.to_lowercase(), "wal");

    store.record_batch(&[
        keplerfile_engine::NewHistoryEntry {
            id: "e1".to_owned(),
            batch_id: "b1".to_owned(),
            folder_id: "inbox".to_owned(),
            folder_name: "Inbox".to_owned(),
            rule_id: "r_pdf".to_owned(),
            rule_name: "Move PDFs".to_owned(),
            strategy_label: "Regla: Move PDFs".to_owned(),
            action_type: PlannedActionKind::Move,
            source_path: r"D:\In\a.pdf".to_owned(),
            dest_path: Some(r"D:\Out\a.pdf".to_owned()),
            file_size: 100,
            modified_at: 1000,
            timestamp: 2000,
            status: HistoryStatus::Applied,
        },
        keplerfile_engine::NewHistoryEntry {
            id: "e2".to_owned(),
            batch_id: "b1".to_owned(),
            folder_id: "logs".to_owned(),
            folder_name: "Logs".to_owned(),
            rule_id: "r_trash".to_owned(),
            rule_name: "Trash Tmp".to_owned(),
            strategy_label: "Regla: Trash Tmp".to_owned(),
            action_type: PlannedActionKind::Trash,
            source_path: r"D:\In\b.log".to_owned(),
            dest_path: None,
            file_size: 50,
            modified_at: 1000,
            timestamp: 2005,
            status: HistoryStatus::ManualRecycleBin,
        },
    ])?;

    let filtered = store.list_entries(&HistoryFilter {
        status: Some(HistoryStatus::ManualRecycleBin),
        ..Default::default()
    })?;
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].id, "e2");

    let by_folder = store.list_entries(&HistoryFilter {
        folder_id: Some("inbox".to_owned()),
        ..Default::default()
    })?;
    assert_eq!(by_folder.len(), 1);
    assert_eq!(by_folder[0].folder_name, "Inbox");

    let by_date_range = store.list_entries(&HistoryFilter {
        date_from: Some(2002),
        date_to: Some(2010),
        ..Default::default()
    })?;
    assert_eq!(by_date_range.len(), 1);
    assert_eq!(by_date_range[0].id, "e2");

    let query_match = store.list_entries(&HistoryFilter {
        query: Some("Move PDFs".to_owned()),
        ..Default::default()
    })?;
    assert_eq!(query_match.len(), 1);
    assert_eq!(query_match[0].id, "e1");

    drop(store);
    let reopened = HistoryStore::open(&db_path)?;
    assert_eq!(reopened.schema_version()?, 2);
    assert_eq!(reopened.list_entries(&HistoryFilter::default())?.len(), 2);

    Ok(())
}

#[tokio::test]
async fn lock_probe_allows_readonly_and_retries_locked_files_with_backoff(
) -> Result<(), Box<dyn std::error::Error>> {
    let tmp = create_sandbox_tempdir()?;
    let ro_path = tmp.path().join("readonly.txt");
    fs::write(&ro_path, b"readonly payload")?;
    let mut perms = fs::metadata(&ro_path)?.permissions();
    perms.set_readonly(true);
    fs::set_permissions(&ro_path, perms.clone())?;

    assert!(matches!(
        probe_file_unlocked(&ro_path),
        LockProbeResult::Unlocked
    ));

    #[allow(clippy::permissions_set_readonly_false)]
    perms.set_readonly(false);
    fs::set_permissions(&ro_path, perms)?;

    let locked_path = tmp.path().join("locked.pdf");
    let mut handle = OpenOptions::new()
        .create(true)
        .write(true)
        .read(true)
        .truncate(true)
        .open(&locked_path)?;
    handle.write_all(b"downloading")?;
    handle.flush()?;

    assert!(matches!(
        probe_file_unlocked(&locked_path),
        LockProbeResult::Locked
    ));

    let fast_policy = RetryPolicy {
        max_attempts: 5,
        base_delay: Duration::from_millis(10),
    };
    let still_locked = wait_until_unlocked(&locked_path, fast_policy).await?;
    assert_eq!(still_locked, UnlockOutcome::StillLocked { attempts: 5 });

    let path_for_task = locked_path.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(35)).await;
        drop(handle);
    });

    let retry_policy = RetryPolicy {
        max_attempts: 5,
        base_delay: Duration::from_millis(20),
    };
    let unlocked = wait_until_unlocked(&path_for_task, retry_policy).await?;
    assert_eq!(unlocked, UnlockOutcome::Unlocked);

    Ok(())
}

#[test]
fn cross_volume_staged_move_verifies_size_clears_hidden_flag_and_resolves_collisions(
) -> Result<(), Box<dyn std::error::Error>> {
    let tmp = create_sandbox_tempdir()?;
    let src_dir = tmp.path().join("src");
    let dst_dir = tmp.path().join("dst");
    fs::create_dir_all(&src_dir)?;
    fs::create_dir_all(&dst_dir)?;

    let src1 = src_dir.join("invoice.pdf");
    let src2 = src_dir.join("invoice_second.pdf");
    let payload = vec![b'K'; 128 * 1024];
    fs::write(&src1, &payload)?;
    fs::write(&src2, b"second payload")?;

    let existing = dst_dir.join("invoice.pdf");
    fs::write(&existing, b"existing")?;

    let echo = EchoSuppressor::new(Duration::from_secs(5));
    let (final_dest, size) = keplerfile_engine::move_via_staged_copy_with_collision(
        &src1,
        &dst_dir.join("invoice.pdf"),
        Some(&echo),
    )?;

    assert_eq!(size, payload.len() as u64);
    assert_eq!(final_dest, dst_dir.join("invoice (1).pdf"));
    assert!(!src1.exists());
    assert_eq!(fs::read(&final_dest)?, payload);
    assert!(echo.should_suppress(&final_dest));

    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        let attrs = fs::metadata(&final_dest)?.file_attributes();
        assert_eq!(attrs & 0x0000_0002, 0);
    }

    let left_entries: Vec<PathBuf> = fs::read_dir(&dst_dir)?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .collect();
    assert_eq!(left_entries.len(), 2);

    Ok(())
}

#[tokio::test]
async fn dry_run_execute_and_transactional_undo_including_collisions_and_case_rename(
) -> Result<(), Box<dyn std::error::Error>> {
    let tmp = create_sandbox_tempdir()?;
    let inbox = tmp.path().join("inbox");
    let archive = tmp.path().join("archive");
    let backup = tmp.path().join("backup");
    let db_path = tmp.path().join("history.db");
    fs::create_dir_all(&inbox)?;
    fs::create_dir_all(&archive)?;
    fs::create_dir_all(&backup)?;

    let pdf_a = inbox.join("report.pdf");
    let pdf_temp = inbox.join("partial.pdf.crdownload");
    let case_txt = inbox.join("NOTES.TXT");
    let copy_png = inbox.join("photo.png");

    fs::write(&pdf_a, b"pdf-content-12345")?;
    fs::write(&pdf_temp, b"incomplete")?;
    fs::write(&case_txt, b"notes-body")?;
    fs::write(&copy_png, b"png-bytes")?;
    fs::write(archive.join("report.pdf"), b"already-here")?;

    let config = make_cfg(
        vec![make_folder("inbox", &inbox, false)],
        vec![
            make_rule(
                "move_pdf",
                1,
                vec![Condition::Extension {
                    values: vec!["pdf".to_owned()],
                    negate: false,
                }],
                RuleAction::Move {
                    destination_dir: archive.clone(),
                    rename_template: None,
                },
            ),
            make_rule(
                "lower_txt",
                2,
                vec![Condition::Extension {
                    values: vec!["txt".to_owned()],
                    negate: false,
                }],
                RuleAction::Rename {
                    template: "notes.txt".to_owned(),
                },
            ),
            make_rule(
                "copy_png",
                3,
                vec![Condition::Extension {
                    values: vec!["png".to_owned()],
                    negate: false,
                }],
                RuleAction::Copy {
                    destination_dir: backup.clone(),
                    rename_template: None,
                },
            ),
        ],
    );

    let dry = run_dry_run_on_disk(&config, "inbox", 0)?;
    assert_eq!(dry.planned_actions.len(), 3);
    assert!(pdf_a.exists());
    assert!(!archive.join("report (1).pdf").exists());

    let history = HistoryStore::open(&db_path)?;
    let snapshots = scan_folder_snapshots(&config.watched_folders[0])?;
    let batch = execute_folder_once(
        &config,
        &config.watched_folders[0],
        &snapshots,
        &history,
        None,
        RetryPolicy::default(),
        0,
    )
    .await?;

    assert_eq!(batch.executed.len(), 3);
    assert!(batch.locked_files.is_empty());
    assert!(!pdf_a.exists());
    assert!(archive.join("report (1).pdf").exists());
    assert!(pdf_temp.exists());
    assert!(copy_png.exists());
    assert!(backup.join("photo.png").exists());

    let actual_case_name = fs::read_dir(&inbox)?
        .filter_map(Result::ok)
        .find(|e| {
            e.file_name()
                .to_string_lossy()
                .eq_ignore_ascii_case("notes.txt")
        })
        .map(|e| e.file_name().to_string_lossy().into_owned());
    assert_eq!(actual_case_name.as_deref(), Some("notes.txt"));

    let pdf_entry = batch
        .executed
        .iter()
        .find(|e| e.rule_id == "move_pdf")
        .cloned()
        .ok_or("missing move_pdf history entry")?;

    fs::write(archive.join("report (1).pdf"), b"tampered-size")?;
    let mismatch_err = undo_entry(&history, &pdf_entry.id, None);
    assert!(matches!(
        mismatch_err,
        Err(EngineError::UndoSizeMismatch { .. })
    ));

    fs::write(archive.join("report (1).pdf"), b"pdf-content-12345")?;
    fs::write(&pdf_a, b"new-user-file")?;
    let collision_err = undo_entry(&history, &pdf_entry.id, None);
    assert!(matches!(
        collision_err,
        Err(EngineError::UndoSourceCollision { .. })
    ));
    assert_eq!(fs::read(&pdf_a)?, b"new-user-file");

    fs::remove_file(&pdf_a)?;

    let batch_undo = undo_batch(&history, &batch.batch_id, None)?;
    assert_eq!(batch_undo.reverted.len(), 3);
    assert!(pdf_a.exists());
    assert!(!archive.join("report (1).pdf").exists());
    assert!(!backup.join("photo.png").exists());
    assert!(copy_png.exists());

    let restored_case_name = fs::read_dir(&inbox)?
        .filter_map(Result::ok)
        .find(|e| {
            e.file_name()
                .to_string_lossy()
                .eq_ignore_ascii_case("notes.txt")
        })
        .map(|e| e.file_name().to_string_lossy().into_owned());
    assert_eq!(restored_case_name.as_deref(), Some("NOTES.TXT"));

    assert!(matches!(
        undo_entry(&history, &pdf_entry.id, None),
        Err(EngineError::AlreadyUndone { .. })
    ));

    Ok(())
}

#[tokio::test]
async fn trash_action_records_manual_recycle_bin_status_and_blocks_engine_undo(
) -> Result<(), Box<dyn std::error::Error>> {
    let tmp = create_sandbox_tempdir()?;
    let inbox = tmp.path().join("inbox");
    let db_path = tmp.path().join("history.db");
    fs::create_dir_all(&inbox)?;

    let disposable = inbox.join("old_temp.log");
    fs::write(&disposable, b"delete-to-recycle-bin")?;

    let config = make_cfg(
        vec![make_folder("inbox", &inbox, false)],
        vec![make_rule(
            "trash_logs",
            1,
            vec![Condition::Extension {
                values: vec!["log".to_owned()],
                negate: false,
            }],
            RuleAction::Trash,
        )],
    );

    let history = HistoryStore::open(&db_path)?;
    let snapshots = scan_folder_snapshots(&config.watched_folders[0])?;
    let batch = execute_folder_once(
        &config,
        &config.watched_folders[0],
        &snapshots,
        &history,
        None,
        RetryPolicy::default(),
        0,
    )
    .await?;

    assert_eq!(batch.executed.len(), 1);
    assert!(!disposable.exists());
    assert_eq!(batch.executed[0].status, HistoryStatus::ManualRecycleBin);
    assert_eq!(batch.executed[0].dest_path, None);

    let err = undo_entry(&history, &batch.executed[0].id, None);
    assert!(matches!(
        err,
        Err(EngineError::TrashRequiresManualRestore { .. })
    ));

    let batch_err = undo_batch(&history, &batch.batch_id, None);
    assert!(matches!(
        batch_err,
        Err(EngineError::TrashRequiresManualRestore { .. })
    ));

    Ok(())
}

#[tokio::test]
async fn watcher_handles_echo_suppression_lock_backoff_pause_and_overflow_recovery(
) -> Result<(), Box<dyn std::error::Error>> {
    let tmp = create_sandbox_tempdir()?;
    let inbox = tmp.path().join("inbox");
    let dest = tmp.path().join("sorted");
    let db_path = tmp.path().join("history.db");
    fs::create_dir_all(&inbox)?;
    fs::create_dir_all(&dest)?;

    let config = make_cfg(
        vec![make_folder("inbox", &inbox, false)],
        vec![
            make_rule(
                "rename_txt",
                1,
                vec![Condition::Extension {
                    values: vec!["txt".to_owned()],
                    negate: false,
                }],
                RuleAction::Rename {
                    template: "sorted_{name}.{ext}".to_owned(),
                },
            ),
            make_rule(
                "move_pdf",
                2,
                vec![Condition::Extension {
                    values: vec!["pdf".to_owned()],
                    negate: false,
                }],
                RuleAction::Move {
                    destination_dir: dest.clone(),
                    rename_template: None,
                },
            ),
        ],
    );

    let history = HistoryStore::open(&db_path)?;
    let handle = start_watcher_engine(
        config.clone(),
        history.clone(),
        WatcherConfig {
            debounce_duration: Duration::from_millis(80),
            echo_ttl: Duration::from_secs(2),
            retry_policy: RetryPolicy {
                max_attempts: 5,
                base_delay: Duration::from_millis(40),
            },
            rescan_delay: Duration::from_millis(40),
            scan_on_start: false,
            utc_offset_secs: 0,
        },
    )?;

    let mut events = handle.subscribe();

    fs::write(inbox.join("hello.txt"), b"txt-payload")?;
    let rename_evt = recv_until(&mut events, Duration::from_secs(5), |evt| {
        matches!(evt, EngineEvent::BatchExecuted(report) if report.executed.iter().any(|e| e.rule_id == "rename_txt"))
    })
    .await;
    assert!(rename_evt.is_some());
    assert!(inbox.join("sorted_hello.txt").exists());

    tokio::time::sleep(Duration::from_millis(250)).await;
    assert!(inbox.join("sorted_hello.txt").exists());
    assert!(!inbox.join("sorted_sorted_hello.txt").exists());

    let locked_pdf = inbox.join("locked_doc.pdf");
    let mut lock_handle = OpenOptions::new()
        .create(true)
        .write(true)
        .read(true)
        .truncate(true)
        .open(&locked_pdf)?;
    lock_handle.write_all(b"busy-pdf")?;
    lock_handle.flush()?;

    let retry_evt = recv_until(&mut events, Duration::from_secs(5), |evt| {
        matches!(evt, EngineEvent::FileQueuedForRetry { .. })
    })
    .await;
    assert!(retry_evt.is_some());

    drop(lock_handle);

    let move_evt = recv_until(&mut events, Duration::from_secs(5), |evt| {
        matches!(evt, EngineEvent::BatchExecuted(report) if report.executed.iter().any(|e| e.rule_id == "move_pdf"))
    })
    .await;
    assert!(move_evt.is_some());
    assert!(dest.join("locked_doc.pdf").exists());

    handle.set_paused(true).await?;
    fs::write(inbox.join("while_paused.pdf"), b"paused-content")?;
    tokio::time::sleep(Duration::from_millis(250)).await;
    assert!(inbox.join("while_paused.pdf").exists());
    assert!(!dest.join("while_paused.pdf").exists());

    handle.set_paused(false).await?;
    let resume_evt = recv_until(&mut events, Duration::from_secs(5), |evt| {
        matches!(evt, EngineEvent::BatchExecuted(report) if report.executed.iter().any(|e| e.source_path.ends_with("while_paused.pdf")))
    })
    .await;
    assert!(resume_evt.is_some());
    assert!(dest.join("while_paused.pdf").exists());

    handle.set_paused(true).await?;
    fs::write(inbox.join("missed_during_overflow.pdf"), b"overflow")?;
    handle.set_paused(false).await?;
    let _ = recv_until(&mut events, Duration::from_secs(5), |evt| {
        matches!(evt, EngineEvent::RescanCompleted { .. })
    })
    .await;

    fs::write(inbox.join("overflow_recovery.pdf"), b"recovery")?;
    handle.inject_overflow_for_test("simulated ReadDirectoryChangesW overflow")?;
    let overflow_evt = recv_until(&mut events, Duration::from_secs(5), |evt| {
        matches!(evt, EngineEvent::WatcherOverflowRecovered { .. })
    })
    .await;
    assert!(overflow_evt.is_some());

    let rescan_evt = recv_until(&mut events, Duration::from_secs(5), |evt| {
        matches!(evt, EngineEvent::RescanCompleted { .. })
    })
    .await;
    assert!(rescan_evt.is_some());
    assert!(dest.join("overflow_recovery.pdf").exists());

    let stats = handle.stats().await?;
    assert!(stats.overflow_recoveries >= 1);

    let mut updated = config;
    updated.rules.push(make_rule(
        "large_files",
        3,
        vec![Condition::Size {
            operator: ComparisonOperator::GreaterThan,
            value: 10,
            unit: SizeUnit::Megabytes,
        }],
        RuleAction::Trash,
    ));
    handle.reload_config(updated).await?;
    let updated_stats = handle.stats().await?;
    assert_eq!(updated_stats.active_rule_count, 3);

    handle.shutdown().await?;
    Ok(())
}

#[test]
fn storage_persists_rules_config_and_appdata_paths() -> Result<(), Box<dyn std::error::Error>> {
    let tmp = create_sandbox_tempdir()?;
    let paths = AppDataPaths::from_data_dir(tmp.path().join("KeplerFile"));
    assert_eq!(
        paths.rules_path,
        tmp.path().join("KeplerFile").join("rules.json")
    );
    assert_eq!(
        paths.history_db_path,
        tmp.path().join("KeplerFile").join("history.db")
    );

    let initial = load_or_init_rules_config(&paths.rules_path)?;
    assert_eq!(initial.schema_version, CURRENT_SCHEMA_VERSION);
    assert!(paths.rules_path.exists());

    let watched = tmp.path().join("Watched");
    fs::create_dir_all(&watched)?;
    let modified = make_cfg(vec![make_folder("w1", &watched, false)], Vec::new());
    save_rules_config(&paths.rules_path, &modified)?;
    let reloaded = load_or_init_rules_config(&paths.rules_path)?;
    assert_eq!(reloaded, modified);
    Ok(())
}

#[tokio::test]
async fn undo_batch_preflight_aborts_atomically_on_collision_and_missing_folder_does_not_crash(
) -> Result<(), Box<dyn std::error::Error>> {
    let tmp = create_sandbox_tempdir()?;
    let inbox = tmp.path().join("inbox");
    let archive = tmp.path().join("archive");
    let missing_dir = tmp.path().join("not_created_yet");
    let db_path = tmp.path().join("history.db");
    fs::create_dir_all(&inbox)?;
    fs::create_dir_all(&archive)?;

    let f1 = inbox.join("first.pdf");
    let f2 = inbox.join("second.pdf");
    fs::write(&f1, b"first-bytes")?;
    fs::write(&f2, b"second-bytes")?;

    let config = make_cfg(
        vec![make_folder("inbox", &inbox, false)],
        vec![make_rule(
            "move_pdfs",
            1,
            vec![Condition::Extension {
                values: vec!["pdf".to_owned()],
                negate: false,
            }],
            RuleAction::Move {
                destination_dir: archive.clone(),
                rename_template: None,
            },
        )],
    );

    let history = HistoryStore::open(&db_path)?;
    let snapshots = scan_folder_snapshots(&config.watched_folders[0])?;
    let batch = execute_folder_once(
        &config,
        &config.watched_folders[0],
        &snapshots,
        &history,
        None,
        RetryPolicy::default(),
        0,
    )
    .await?;
    assert_eq!(batch.executed.len(), 2);

    fs::write(&f1, b"blocking-new-file")?;

    let undo_err = undo_batch(&history, &batch.batch_id, None);
    assert!(matches!(
        undo_err,
        Err(EngineError::UndoSourceCollision { .. })
    ));
    assert!(archive.join("first.pdf").exists());
    assert!(archive.join("second.pdf").exists());
    assert!(!f2.exists());

    let missing_cfg = make_cfg(
        vec![make_folder("missing", &missing_dir, false)],
        Vec::new(),
    );
    let handle = start_watcher_engine(missing_cfg, history, WatcherConfig::default())?;
    let stats = handle.stats().await?;
    assert_eq!(stats.watched_folder_count, 1);
    handle.shutdown().await?;

    Ok(())
}

#[tokio::test]
async fn copy_undo_entry_sends_copy_to_recycle_bin_while_preserving_source(
) -> Result<(), Box<dyn std::error::Error>> {
    let tmp = create_sandbox_tempdir()?;
    let inbox = tmp.path().join("inbox");
    let backup = tmp.path().join("backup");
    let db_path = tmp.path().join("history.db");
    fs::create_dir_all(&inbox)?;
    fs::create_dir_all(&backup)?;

    let orig = inbox.join("contract.pdf");
    fs::write(&orig, b"important-contract-data")?;

    let config = make_cfg(
        vec![make_folder("inbox", &inbox, false)],
        vec![make_rule(
            "copy_pdf",
            1,
            vec![Condition::Extension {
                values: vec!["pdf".to_owned()],
                negate: false,
            }],
            RuleAction::Copy {
                destination_dir: backup.clone(),
                rename_template: None,
            },
        )],
    );

    let history = HistoryStore::open(&db_path)?;
    let snapshots = scan_folder_snapshots(&config.watched_folders[0])?;
    let batch = execute_folder_once(
        &config,
        &config.watched_folders[0],
        &snapshots,
        &history,
        None,
        RetryPolicy::default(),
        0,
    )
    .await?;

    assert_eq!(batch.executed.len(), 1);
    let copied = backup.join("contract.pdf");
    assert!(orig.exists());
    assert!(copied.exists());

    fs::write(&copied, b"changed")?;
    assert!(matches!(
        undo_entry(&history, &batch.executed[0].id, None),
        Err(EngineError::UndoSizeMismatch { .. })
    ));

    fs::write(&copied, b"important-contract-data")?;
    let undone = undo_entry(&history, &batch.executed[0].id, None)?;
    assert_eq!(undone.status, HistoryStatus::Undone);
    assert!(orig.exists());
    assert!(!copied.exists());

    Ok(())
}

#[test]
fn sqlite_v1_database_migrates_cleanly_to_v2_and_preserves_rows(
) -> Result<(), Box<dyn std::error::Error>> {
    let tmp = create_sandbox_tempdir()?;
    let db_path = tmp.path().join("legacy_v1.db");
    let conn = rusqlite::Connection::open(&db_path)?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_migrations (
            version INTEGER PRIMARY KEY,
            applied_at INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS action_history (
            id TEXT PRIMARY KEY,
            batch_id TEXT NOT NULL,
            rule_id TEXT NOT NULL,
            rule_name TEXT NOT NULL,
            action_type TEXT NOT NULL,
            source_path TEXT NOT NULL,
            dest_path TEXT,
            file_size INTEGER NOT NULL,
            modified_at INTEGER NOT NULL,
            timestamp INTEGER NOT NULL,
            status TEXT NOT NULL
        );
        INSERT INTO schema_migrations (version, applied_at) VALUES (1, 100);
        INSERT INTO action_history (
            id, batch_id, rule_id, rule_name, action_type,
            source_path, dest_path, file_size, modified_at, timestamp, status
        ) VALUES (
            'legacy_1', 'b_legacy', 'r1', 'Legacy Rule', 'move',
            'D:\\Src\\doc.pdf', 'D:\\Dst\\doc.pdf', 42, 1000, 1500, 'applied'
        );
        PRAGMA user_version = 1;",
    )?;
    drop(conn);

    let store = HistoryStore::open(&db_path)?;
    assert_eq!(store.schema_version()?, 2);
    let entries = store.list_entries(&HistoryFilter::default())?;
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].id, "legacy_1");
    assert_eq!(entries[0].folder_id, "");
    assert_eq!(entries[0].strategy_label, "");
    Ok(())
}

#[test]
fn content_extractor_reads_txt_and_docx_and_handles_corrupt_pdf_gracefully(
) -> Result<(), Box<dyn std::error::Error>> {
    let tmp = create_sandbox_tempdir()?;
    let txt_path = tmp.path().join("big.txt");
    let large_payload = "palabra ".repeat(12_000);
    fs::write(&txt_path, large_payload.as_bytes())?;
    let txt_size = fs::metadata(&txt_path)?.len();
    let txt_preview = extract_file_content_preview(
        &txt_path,
        txt_size,
        ContentExtractOptions {
            enabled: true,
            max_content_scan_mb: 15,
        },
    )?;
    let txt_text = txt_preview.ok_or("expected txt preview")?;
    assert!(txt_text.len() <= 65_536);
    assert!(txt_text.contains("palabra"));

    let skipped_by_cap = extract_file_content_preview(
        &txt_path,
        20 * 1_048_576,
        ContentExtractOptions {
            enabled: true,
            max_content_scan_mb: 15,
        },
    )?;
    assert!(skipped_by_cap.is_none());

    let docx_path = tmp.path().join("informe.docx");
    create_test_docx(&docx_path, "Arquitectura fotovoltaica y paneles solares")?;
    let docx_size = fs::metadata(&docx_path)?.len();
    let docx_preview =
        extract_file_content_preview(&docx_path, docx_size, ContentExtractOptions::default())?;
    assert_eq!(
        docx_preview.as_deref(),
        Some("Arquitectura fotovoltaica y paneles solares")
    );

    let corrupt_pdf = tmp.path().join("broken.pdf");
    fs::write(&corrupt_pdf, b"%PDF-1.7\nnot-actually-valid-pdf-stream")?;
    let pdf_size = fs::metadata(&corrupt_pdf)?.len();
    let pdf_preview =
        extract_file_content_preview(&corrupt_pdf, pdf_size, ContentExtractOptions::default())?;
    assert!(pdf_preview.is_none());

    Ok(())
}

#[tokio::test]
async fn smart_topic_clustering_exclusions_date_mode_and_enriched_history_work_end_to_end(
) -> Result<(), Box<dyn std::error::Error>> {
    let tmp = create_sandbox_tempdir()?;
    let inbox = tmp.path().join("inbox");
    let excluded_sub = inbox.join("KeepDir");
    let db_path = tmp.path().join("history.db");
    fs::create_dir_all(&inbox)?;
    fs::create_dir_all(&excluded_sub)?;

    let doc1 = inbox.join("alpha.txt");
    let doc2 = inbox.join("beta.docx");
    let doc3 = inbox.join("gamma.txt");
    let solo = inbox.join("solo.txt");
    let excluded_file = inbox.join("secret_keep.txt");
    let nested_excluded = excluded_sub.join("inside_keep.txt");

    fs::write(
        &doc1,
        b"Presupuesto astronomia telescopios astronomia orbitales",
    )?;
    create_test_docx(
        &doc2,
        "Observatorio de astronomia profunda y telescopios modernos",
    )?;
    fs::write(&doc3, b"Notas de astronomia estelar y galaxias")?;
    fs::write(&solo, b"Receta de pan artesanal masa madre")?;
    fs::write(&excluded_file, b"Astronomia telescopios no mover")?;
    fs::write(&nested_excluded, b"Astronomia dentro de carpeta excluida")?;

    let folder = WatchedFolder {
        id: "inbox".to_owned(),
        name: "Bandeja Inteligente".to_owned(),
        path: inbox.clone(),
        enabled: true,
        recursive: true,
        exclusions: vec![
            ExclusionEntry {
                id: "ex1".to_owned(),
                kind: ExclusionKind::File,
                pattern: "secret_keep.txt".to_owned(),
            },
            ExclusionEntry {
                id: "ex2".to_owned(),
                kind: ExclusionKind::Directory,
                pattern: "KeepDir".to_owned(),
            },
        ],
        organization_override: None,
    };

    let config = RulesConfig {
        organization: OrganizationSettings {
            mode: OrganizationMode::ByTopicCluster,
            min_topic_group_size: 3,
            ..OrganizationSettings::default()
        },
        ..make_cfg(vec![folder.clone()], Vec::new())
    };

    let dry = run_dry_run_on_disk(&config, "inbox", 0)?;
    assert_eq!(dry.planned_actions.len(), 3);
    assert!(dry
        .skipped_files
        .iter()
        .any(|s| matches!(s.reason, SkipReason::Excluded { .. })));

    let extract_opts = ContentExtractOptions::default();
    let snapshots =
        scan_folder_snapshots_with_options(&folder, &config.global_exclusions, extract_opts)?;
    let history = HistoryStore::open(&db_path)?;
    let batch = execute_folder_once(
        &config,
        &folder,
        &snapshots,
        &history,
        None,
        RetryPolicy::default(),
        0,
    )
    .await?;

    assert_eq!(batch.executed.len(), 3);
    for entry in &batch.executed {
        assert_eq!(entry.folder_id, "inbox");
        assert_eq!(entry.folder_name, "Bandeja Inteligente");
        assert!(entry.strategy_label.starts_with("Tema: Astronom"));
        let dest = entry.dest_path.as_ref().ok_or("missing dest path")?;
        assert!(Path::new(dest).exists());
    }
    assert!(solo.exists());
    assert!(excluded_file.exists());
    assert!(nested_excluded.exists());

    let undo = undo_batch(&history, &batch.batch_id, None)?;
    assert_eq!(undo.reverted.len(), 3);
    assert!(doc1.exists());
    assert!(doc2.exists());
    assert!(doc3.exists());

    let date_dir = tmp.path().join("date_box");
    fs::create_dir_all(&date_dir)?;
    let date_file = date_dir.join("comprobante.txt");
    fs::write(&date_file, b"archivo para fecha")?;
    let date_folder = make_folder("date_id", &date_dir, true);
    let date_cfg = RulesConfig {
        organization: OrganizationSettings {
            mode: OrganizationMode::ByDate,
            date_format: DateFormatOption::YearSlashMonth,
            ..OrganizationSettings::default()
        },
        ..make_cfg(vec![date_folder.clone()], Vec::new())
    };
    let date_dry = run_dry_run_on_disk(&date_cfg, "date_id", 0)?;
    assert_eq!(date_dry.planned_actions.len(), 1);
    assert!(date_dry.planned_actions[0]
        .reason_label
        .as_deref()
        .is_some_and(|l| l.starts_with("Fecha: ")));

    Ok(())
}

#[derive(Debug, Clone)]
struct CapturedHttpRequest {
    request_line: String,
    headers_lower: String,
    body: String,
}

async fn spawn_mock_http_server<F>(
    handler: F,
) -> Result<
    (
        String,
        Arc<Mutex<Vec<CapturedHttpRequest>>>,
        tokio::task::JoinHandle<()>,
    ),
    Box<dyn std::error::Error>,
>
where
    F: Fn(usize, &CapturedHttpRequest) -> String + Send + Sync + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let port = listener.local_addr()?.port();
    let captured = Arc::new(Mutex::new(Vec::new()));
    let captured_clone = Arc::clone(&captured);
    let handler_arc = Arc::new(handler);

    let handle = tokio::spawn(async move {
        let mut idx = 0usize;
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            let mut buf = Vec::with_capacity(8192);
            let mut chunk = [0u8; 4096];
            let mut header_end = None;

            while header_end.is_none() {
                match stream.read(&mut chunk).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        buf.extend_from_slice(&chunk[..n]);
                        header_end = buf.windows(4).position(|w| w == b"\r\n\r\n");
                    }
                }
            }

            let Some(end_pos) = header_end else {
                continue;
            };
            let body_start = end_pos + 4;
            let header_text = String::from_utf8_lossy(&buf[..end_pos]).into_owned();
            let request_line = header_text.lines().next().unwrap_or("").to_owned();
            let headers_lower = header_text.to_ascii_lowercase();
            let content_length = headers_lower
                .lines()
                .find_map(|line| {
                    line.strip_prefix("content-length:")
                        .and_then(|v| v.trim().parse::<usize>().ok())
                })
                .unwrap_or(0);

            while buf.len() < body_start + content_length {
                match stream.read(&mut chunk).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => buf.extend_from_slice(&chunk[..n]),
                }
            }

            let body_end = (body_start + content_length).min(buf.len());
            let body = String::from_utf8_lossy(&buf[body_start..body_end]).into_owned();
            let req = CapturedHttpRequest {
                request_line,
                headers_lower,
                body,
            };

            let req_index = idx;
            idx += 1;
            if let Ok(mut guard) = captured_clone.lock() {
                guard.push(req.clone());
            }

            let response_json = (handler_arc)(req_index, &req);
            let http_response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                response_json.len(),
                response_json
            );
            let _ = stream.write_all(http_response.as_bytes()).await;
            let _ = stream.shutdown().await;
        }
    });

    Ok((format!("http://127.0.0.1:{port}"), captured, handle))
}

#[test]
fn secrets_store_validates_masks_and_never_serializes_in_rules_json(
) -> Result<(), Box<dyn std::error::Error>> {
    let tmp = create_sandbox_tempdir()?;
    let paths = AppDataPaths::from_data_dir(tmp.path().join("app_data"));
    let secrets = InMemorySecretStore::default();

    assert!(secrets.set_ai_api_key(AiSlot::Primary, "   ").is_err());
    assert!(secrets.set_ai_api_key(AiSlot::Primary, "bad\nkey").is_err());

    secrets.set_ai_api_key(AiSlot::Primary, "  AIzaSyDemoSecret9876  ")?;
    let status = secrets.get_ai_key_status(AiSlot::Primary)?;
    assert!(status.has_api_key);
    assert_eq!(status.masked_hint.as_deref(), Some("AIz••••9876"));

    secrets.clear_ai_api_key(AiSlot::Primary)?;
    assert!(!secrets.get_ai_key_status(AiSlot::Primary)?.has_api_key);

    let mut config = make_cfg(Vec::new(), Vec::new());
    config.ai.enabled = true;
    save_rules_config(&paths.rules_path, &config)?;
    let disk_json = fs::read_to_string(&paths.rules_path)?;
    assert!(!disk_json.contains("AIzaSyDemoSecret9876"));
    assert!(!disk_json.contains("api_key"));

    Ok(())
}

#[tokio::test]
async fn ai_single_stage_gemini_mock_dry_run_execute_history_and_undo(
) -> Result<(), Box<dyn std::error::Error>> {
    let tmp = create_sandbox_tempdir()?;
    let inbox = tmp.path().join("inbox");
    let db_path = tmp.path().join("history.db");
    fs::create_dir_all(&inbox)?;

    let recibo = inbox.join("recibo_enero.txt");
    fs::write(&recibo, b"Factura electricidad enero 2026 total 45 EUR")?;
    let recibo_str = recibo.to_string_lossy().into_owned();

    let (base_url, captured, server_handle) = spawn_mock_http_server(move |req_idx, _req| {
        if req_idx == 0 {
            json!({
                "candidates": [{
                    "content": {
                        "parts": [{ "text": r#"{"status":"ok"}"# }]
                    }
                }]
            })
            .to_string()
        } else {
            let arr_json = serde_json::to_string(&json!([
                {
                    "source_path": recibo_str,
                    "target_subfolder": "Finanzas/Luz",
                    "suggested_filename": "Factura_Luz_Enero.txt",
                    "reason": "Factura de servicio eléctrico"
                }
            ]))
            .unwrap_or_default();
            json!({
                "candidates": [{
                    "content": {
                        "parts": [
                            { "thought": true, "text": "thinking internally" },
                            { "text": format!("```json\n{arr_json}\n```") }
                        ]
                    }
                }]
            })
            .to_string()
        }
    })
    .await?;

    let secrets = InMemorySecretStore::with_key(AiSlot::Primary, "secret-gemini-key-test")?;
    let mut config = make_cfg(vec![make_folder("inbox", &inbox, true)], Vec::new());
    config.organization = OrganizationSettings {
        mode: OrganizationMode::AiOrganized,
        ..OrganizationSettings::default()
    };
    config.ai = AiSettings {
        enabled: true,
        pipeline_mode: AiPipelineMode::SingleStage,
        primary_provider: AiProviderConfig {
            provider_kind: AiProviderKind::Gemini,
            base_url,
            model: "gemini-2.5-flash".to_owned(),
            custom_instructions: "Organizar facturas por servicio".to_owned(),
        },
        secondary_provider: None,
        send_document_content: true,
        max_chars_per_file: 500,
        max_files_per_batch: 10,
        allow_auto_watcher_ai: false,
        timeout_secs: 15,
    };

    let ping_msg = test_ai_connection(&config.ai, AiSlot::Primary, &secrets).await?;
    assert!(ping_msg.contains("gemini-2.5-flash"));

    let dry = run_dry_run_with_ai_on_disk(&config, "inbox", 0, &secrets).await?;
    assert_eq!(dry.planned_actions.len(), 1);
    assert_eq!(
        dry.planned_actions[0].destination_path,
        Some(
            inbox
                .join("Finanzas")
                .join("Luz")
                .join("Factura_Luz_Enero.txt")
        )
    );
    assert_eq!(
        dry.planned_actions[0].reason_label.as_deref(),
        Some("IA: Factura de servicio eléctrico")
    );

    let history = HistoryStore::open(&db_path)?;
    let batch = execute_folder_by_id_with_ai_on_disk(
        &config,
        "inbox",
        &history,
        None,
        RetryPolicy::default(),
        0,
        &secrets,
    )
    .await?;
    assert_eq!(batch.executed.len(), 1);
    assert_eq!(
        batch.executed[0].strategy_label,
        "IA: Factura de servicio eléctrico"
    );
    let dest_after_exec = inbox
        .join("Finanzas")
        .join("Luz")
        .join("Factura_Luz_Enero.txt");
    assert!(dest_after_exec.exists());
    assert!(!recibo.exists());

    let undo = undo_batch(&history, &batch.batch_id, None)?;
    assert_eq!(undo.reverted.len(), 1);
    assert!(recibo.exists());
    assert!(!dest_after_exec.exists());

    let recorded = captured
        .lock()
        .map_err(|_| "captured lock poisoned")?
        .clone();
    assert!(recorded.len() >= 3);
    assert!(recorded[0]
        .request_line
        .contains("/v1beta/models/gemini-2.5-flash:generateContent"));
    assert!(recorded[0]
        .headers_lower
        .contains("x-goog-api-key: secret-gemini-key-test"));
    assert!(recorded[1].body.contains("Factura electricidad enero 2026"));

    server_handle.abort();
    Ok(())
}

#[tokio::test]
async fn ai_dual_stage_chained_mock_respects_exclusions_content_cap_and_blocks_malicious_paths(
) -> Result<(), Box<dyn std::error::Error>> {
    let tmp = create_sandbox_tempdir()?;
    let inbox = tmp.path().join("inbox");
    let existing_projects = inbox.join("ProyectosActivos");
    let excluded_dir = inbox.join("Confidencial");
    let db_path = tmp.path().join("history.db");
    fs::create_dir_all(&existing_projects)?;
    fs::create_dir_all(&excluded_dir)?;

    let contrato = inbox.join("contrato.txt");
    let long_text = format!("CONTENIDO_UNICO_CONTRATO {}", "detalle ".repeat(120));
    fs::write(&contrato, long_text.as_bytes())?;

    let plan_docx = inbox.join("arquitectura.docx");
    create_test_docx(&plan_docx, "Diseno modular de arquitectura KeplerFile")?;

    let excluded_file = inbox.join("nomina_privada.txt");
    fs::write(&excluded_file, b"DATO_SECRETO_ARCHIVO_EXCLUIDO")?;

    let excluded_nested = excluded_dir.join("interno.txt");
    fs::write(&excluded_nested, b"DATO_SECRETO_CARPETA_EXCLUIDA")?;

    let evil_rel = inbox.join("evil_rel.pdf");
    let evil_abs = inbox.join("evil_abs.pdf");
    let evil_spoof = inbox.join("evil_spoof.pdf");
    let evil_reserved = inbox.join("evil_reserved.pdf");
    for p in [&evil_rel, &evil_abs, &evil_spoof, &evil_reserved] {
        fs::write(p, b"pdf placeholder")?;
    }

    let c_str = contrato.to_string_lossy().into_owned();
    let d_str = plan_docx.to_string_lossy().into_owned();
    let er_str = evil_rel.to_string_lossy().into_owned();
    let ea_str = evil_abs.to_string_lossy().into_owned();
    let es_str = evil_spoof.to_string_lossy().into_owned();
    let ev_str = evil_reserved.to_string_lossy().into_owned();

    let (base_url, captured, server_handle) = spawn_mock_http_server(move |req_idx, req| {
        if req_idx % 2 == 0 {
            let summaries = serde_json::to_string(&json!([
                {
                    "source_path": c_str,
                    "topic": "Contratos",
                    "summary": "Contrato comercial principal",
                    "category": "Legal",
                    "suggested_filename": "Contrato_Principal.txt"
                },
                {
                    "source_path": d_str,
                    "topic": "Arquitectura",
                    "summary": "Diseño del sistema",
                    "category": "Ingeniería",
                    "suggested_filename": null
                }
            ]))
            .unwrap_or_default();
            json!({
                "choices": [{
                    "message": {
                        "content": format!("```json\n{summaries}\n```")
                    }
                }]
            })
            .to_string()
        } else {
            let body_json: Value = serde_json::from_str(&req.body).unwrap_or(Value::Null);
            let user_msg = body_json["messages"][1]["content"].as_str().unwrap_or("");
            let proposals = serde_json::to_string(&json!({
                "proposals": [
                    {
                        "source_path": c_str,
                        "target_subfolder": "ProyectosActivos/2026",
                        "suggested_filename": "Contrato_Principal.txt",
                        "reason": format!("Clasificado ({})", user_msg.len())
                    },
                    {
                        "source_path": d_str,
                        "target_subfolder": "ProyectosActivos/2026",
                        "suggested_filename": null,
                        "reason": "Ingeniería modular"
                    },
                    {
                        "source_path": er_str,
                        "target_subfolder": r"..\..\Windows",
                        "suggested_filename": null,
                        "reason": "Traversal malicioso"
                    },
                    {
                        "source_path": ea_str,
                        "target_subfolder": r"C:\Windows\System32",
                        "suggested_filename": null,
                        "reason": "Ruta absoluta"
                    },
                    {
                        "source_path": es_str,
                        "target_subfolder": "ProyectosActivos",
                        "suggested_filename": "payload.exe",
                        "reason": "Spoofing"
                    },
                    {
                        "source_path": ev_str,
                        "target_subfolder": "ProyectosActivos",
                        "suggested_filename": "CON.pdf",
                        "reason": "Reservado"
                    }
                ]
            }))
            .unwrap_or_default();
            json!({
                "choices": [{
                    "message": { "content": proposals }
                }]
            })
            .to_string()
        }
    })
    .await?;

    let secrets = InMemorySecretStore::default();
    secrets.set_ai_api_key(AiSlot::Primary, "local-stage1-key")?;
    secrets.set_ai_api_key(AiSlot::Secondary, "openai-stage2-key")?;

    let folder = WatchedFolder {
        exclusions: vec![
            ExclusionEntry {
                id: "ex_f".to_owned(),
                kind: ExclusionKind::File,
                pattern: "nomina_privada.txt".to_owned(),
            },
            ExclusionEntry {
                id: "ex_d".to_owned(),
                kind: ExclusionKind::Directory,
                pattern: "Confidencial".to_owned(),
            },
        ],
        ..make_folder("inbox", &inbox, true)
    };

    let mut config = make_cfg(vec![folder], Vec::new());
    config.organization = OrganizationSettings {
        mode: OrganizationMode::AiOrganized,
        ..OrganizationSettings::default()
    };
    config.ai = AiSettings {
        enabled: true,
        pipeline_mode: AiPipelineMode::DualStage,
        primary_provider: AiProviderConfig {
            provider_kind: AiProviderKind::OpenAiCompatible,
            base_url: format!("{base_url}/v1"),
            model: "qwen2.5:7b".to_owned(),
            custom_instructions: "Resume documentos".to_owned(),
        },
        secondary_provider: Some(AiProviderConfig {
            provider_kind: AiProviderKind::OpenAi,
            base_url: format!("{base_url}/v1"),
            model: "gpt-4o-mini".to_owned(),
            custom_instructions: "Agrupa en proyectos".to_owned(),
        }),
        send_document_content: true,
        max_chars_per_file: 200,
        max_files_per_batch: 25,
        allow_auto_watcher_ai: false,
        timeout_secs: 15,
    };

    let dry = run_dry_run_with_ai_on_disk(&config, "inbox", 0, &secrets).await?;
    assert_eq!(dry.planned_actions.len(), 2);
    assert_eq!(
        dry.skipped_files
            .iter()
            .filter(|s| matches!(s.reason, SkipReason::BlockedDestination { .. }))
            .count(),
        4
    );

    let history = HistoryStore::open(&db_path)?;
    let batch = execute_folder_by_id_with_ai_on_disk(
        &config,
        "inbox",
        &history,
        None,
        RetryPolicy::default(),
        0,
        &secrets,
    )
    .await?;
    assert_eq!(batch.executed.len(), 2);
    assert!(existing_projects
        .join("2026")
        .join("Contrato_Principal.txt")
        .exists());
    assert!(existing_projects
        .join("2026")
        .join("arquitectura.docx")
        .exists());
    assert!(excluded_file.exists());
    assert!(excluded_nested.exists());
    assert!(evil_rel.exists());
    assert!(evil_abs.exists());
    assert!(evil_spoof.exists());
    assert!(evil_reserved.exists());

    let mut no_content_cfg = config.clone();
    no_content_cfg.ai.send_document_content = false;
    let _ = run_dry_run_with_ai_on_disk(&no_content_cfg, "inbox", 0, &secrets).await?;

    let recorded = captured
        .lock()
        .map_err(|_| "captured lock poisoned")?
        .clone();
    assert_eq!(recorded.len(), 6);

    let stage1_req = &recorded[0];
    assert!(stage1_req
        .headers_lower
        .contains("authorization: bearer local-stage1-key"));
    assert!(!stage1_req.body.contains("nomina_privada.txt"));
    assert!(!stage1_req.body.contains("DATO_SECRETO"));
    assert!(!stage1_req.body.contains("Confidencial"));
    assert!(stage1_req.body.contains("CONTENIDO_UNICO_CONTRATO"));
    assert!(stage1_req
        .body
        .contains("Diseno modular de arquitectura KeplerFile"));

    let stage1_body_json: Value = serde_json::from_str(&stage1_req.body)?;
    let stage1_prompt_json: Value = serde_json::from_str(
        stage1_body_json["messages"][1]["content"]
            .as_str()
            .unwrap_or(""),
    )?;
    let files_arr = stage1_prompt_json["files"]
        .as_array()
        .ok_or("missing files array")?;
    let contrato_entry = files_arr
        .iter()
        .find(|f| f["file_name"] == "contrato.txt")
        .ok_or("missing contrato entry")?;
    let excerpt_len = contrato_entry["content_excerpt"]
        .as_str()
        .ok_or("missing excerpt")?
        .chars()
        .count();
    assert!(excerpt_len <= 200);

    let stage2_req = &recorded[1];
    assert!(stage2_req
        .headers_lower
        .contains("authorization: bearer openai-stage2-key"));
    assert!(stage2_req.body.contains("ProyectosActivos"));
    assert!(stage2_req.body.contains("Contrato comercial principal"));

    let no_content_stage1 = &recorded[4];
    assert!(!no_content_stage1.body.contains("content_excerpt"));

    server_handle.abort();
    Ok(())
}
