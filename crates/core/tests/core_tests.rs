#![deny(clippy::unwrap_used)]
#![deny(clippy::expect_used)]

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use keplerfile_core::{
    civil_date_from_unix, detect_rule_cycles, evaluate_rule, export_rules_json, import_rules_json,
    is_ignored_temp_extension, plan_folder_run, resolve_collision, validate_config,
    validate_directory_safety, validate_file_safety, validate_rule_save, ComparisonOperator,
    Condition, CoreError, EvaluationContext, FileSnapshot, MatchMode, NormalizedWindowsPath,
    PathSafetyViolation, PlannedActionKind, Rule, RuleAction, RulesConfig, SimulationOptions,
    SizeUnit, SkipReason, TextOperator, WatchedFolder, CURRENT_SCHEMA_VERSION,
};

fn ctx() -> EvaluationContext {
    EvaluationContext {
        now_unix_secs: 1_795_900_800,
        utc_offset_secs: 0,
    }
}

fn folder(id: &str, name: &str, path: &str, recursive: bool) -> WatchedFolder {
    WatchedFolder {
        id: id.to_owned(),
        name: name.to_owned(),
        path: PathBuf::from(path),
        enabled: true,
        recursive,
    }
}

fn rule(id: &str, priority: u32, conditions: Vec<Condition>, action: RuleAction) -> Rule {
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

fn no_existing_paths(_: &Path) -> bool {
    false
}

#[test]
fn config_json_roundtrip_and_schema_validation() -> Result<(), CoreError> {
    let config = RulesConfig {
        schema_version: CURRENT_SCHEMA_VERSION,
        global_paused: false,
        watched_folders: vec![folder(
            "inbox",
            "Downloads",
            r"C:\Users\Alice\Downloads",
            false,
        )],
        rules: vec![rule(
            "pdfs",
            1,
            vec![Condition::Extension {
                values: vec!["pdf".to_owned()],
                negate: false,
            }],
            RuleAction::Move {
                destination_dir: PathBuf::from(r"D:\Archive\{year}\{month}"),
                rename_template: Some("{year}-{month}-{day}_{name}.{ext}".to_owned()),
            },
        )],
    };

    let json = export_rules_json(&config)?;
    let parsed = import_rules_json(&json)?;
    assert_eq!(parsed, config);
    assert!(parsed.rules[0].stop_on_match);
    Ok(())
}

#[test]
fn json_import_rejects_wrong_schema_and_unknown_fields() {
    let wrong_version = r#"{
        "schema_version": 99,
        "watched_folders": [],
        "rules": []
    }"#;
    let err = import_rules_json(wrong_version);
    assert!(matches!(
        err,
        Err(CoreError::UnsupportedSchemaVersion {
            expected: 1,
            found: 99
        })
    ));

    let unknown_field = r#"{
        "schema_version": 1,
        "unexpected_key": true,
        "watched_folders": [],
        "rules": []
    }"#;
    assert!(matches!(
        import_rules_json(unknown_field),
        Err(CoreError::InvalidConfigJson(_))
    ));
}

#[test]
fn json_import_applies_default_stop_on_match_true() -> Result<(), CoreError> {
    let minimal_json = r#"{
        "schema_version": 1,
        "watched_folders": [
            {
                "id": "dl",
                "name": "Downloads",
                "path": "C:\\Users\\Alice\\Downloads"
            }
        ],
        "rules": [
            {
                "id": "r1",
                "name": "Trash logs",
                "match_mode": "AND",
                "conditions": [
                    { "type": "extension", "values": ["log"] }
                ],
                "action": { "type": "trash" }
            }
        ]
    }"#;
    let parsed = import_rules_json(minimal_json)?;
    assert!(parsed.rules[0].stop_on_match);
    assert!(parsed.rules[0].enabled);
    assert!(parsed.watched_folders[0].enabled);
    Ok(())
}

#[test]
fn protected_windows_paths_and_roots_are_blocked() {
    let blocked_dirs = [
        (r"C:\", PathSafetyViolation::DriveRoot),
        (r"D:\", PathSafetyViolation::DriveRoot),
        ("C:/", PathSafetyViolation::DriveRoot),
        (r"\\?\C:\", PathSafetyViolation::DriveRoot),
        (r"\\server\share\", PathSafetyViolation::DriveRoot),
        (r"C:\Windows", PathSafetyViolation::WindowsDirectory),
        ("c:/windows/system32", PathSafetyViolation::WindowsDirectory),
        (
            r"\\?\C:\Windows\System32",
            PathSafetyViolation::WindowsDirectory,
        ),
        (
            r"C:\Users\..\Windows\Temp",
            PathSafetyViolation::WindowsDirectory,
        ),
        (
            r"C:\Windows \System32",
            PathSafetyViolation::WindowsDirectory,
        ),
        (r"C:\Windows.", PathSafetyViolation::WindowsDirectory),
        (r"C:\Program Files", PathSafetyViolation::ProgramFiles),
        (
            r"D:\program files\Vendor",
            PathSafetyViolation::ProgramFiles,
        ),
        (
            r"C:\Program Files (x86)\App",
            PathSafetyViolation::ProgramFilesX86,
        ),
        (
            r"C:\ProgramData\Microsoft",
            PathSafetyViolation::ProgramData,
        ),
        (
            r"C:\Users\Alice\AppData\Roaming\KeplerFile",
            PathSafetyViolation::AppData,
        ),
        (r"C:\AppData\Local\KeplerFile", PathSafetyViolation::AppData),
        (r"D:\Users\AnyUser\AppData", PathSafetyViolation::AppData),
        (
            r"D:\Profiles\Bob\appdata\Local",
            PathSafetyViolation::AppData,
        ),
        (r"C:\$Recycle.Bin\S-1-5-21", PathSafetyViolation::RecycleBin),
        (r"D:\$recycle.bin", PathSafetyViolation::RecycleBin),
        ("C:relative", PathSafetyViolation::NotAbsolute),
        (r"downloads\files", PathSafetyViolation::NotAbsolute),
        (r"\Windows", PathSafetyViolation::NotAbsolute),
        (r"C:\Users\..\..", PathSafetyViolation::TraversalAboveRoot),
    ];

    for (raw, expected) in blocked_dirs {
        let result = validate_directory_safety(Path::new(raw));
        assert_eq!(result.err(), Some(expected), "failed for dir {raw}");
    }

    assert_eq!(
        validate_file_safety(Path::new(r"C:\pagefile.sys")).err(),
        Some(PathSafetyViolation::FileInDriveRoot)
    );
    assert_eq!(
        validate_file_safety(Path::new(r"C:\Users\Alice\Downloads\CON.txt")).err(),
        Some(PathSafetyViolation::ReservedWindowsName {
            name: "CON.txt".to_owned()
        })
    );
    assert_eq!(
        validate_file_safety(Path::new(r"C:\Users\Alice\Downloads\nul")).err(),
        Some(PathSafetyViolation::ReservedWindowsName {
            name: "nul".to_owned()
        })
    );

    assert!(validate_directory_safety(Path::new(r"C:\Users\Alice\Downloads")).is_ok());
    assert!(
        validate_directory_safety(Path::new(r"C:\Users\Alice\Documents\Windows Notes")).is_ok()
    );
    assert!(validate_file_safety(Path::new(r"D:\Inbox\report.pdf")).is_ok());
}

#[test]
fn temp_download_extensions_and_symlinks_are_ignored() -> Result<(), CoreError> {
    for name in [
        "file.crdownload",
        "file.CRDOWNLOAD",
        "movie.mp4.part",
        "installer.tmp",
        "archive.opdownload",
        "setup.download",
    ] {
        assert!(
            is_ignored_temp_extension(Path::new(name)),
            "expected temp {name}"
        );
    }
    assert!(!is_ignored_temp_extension(Path::new("report.pdf")));

    let f = folder("inbox", "Inbox", r"C:\Users\Alice\Inbox", false);
    let r = rule(
        "move_all",
        1,
        vec![Condition::Size {
            operator: ComparisonOperator::GreaterOrEqual,
            value: 0,
            unit: SizeUnit::Bytes,
        }],
        RuleAction::Move {
            destination_dir: PathBuf::from(r"D:\Sorted"),
            rename_template: None,
        },
    );
    let config = RulesConfig {
        schema_version: CURRENT_SCHEMA_VERSION,
        global_paused: false,
        watched_folders: vec![f.clone()],
        rules: vec![r],
    };

    let mut symlink =
        FileSnapshot::from_path(PathBuf::from(r"C:\Users\Alice\Inbox\link.txt"), 10, 100);
    symlink.is_symlink = true;
    let mut reparse =
        FileSnapshot::from_path(PathBuf::from(r"C:\Users\Alice\Inbox\onedrive.txt"), 10, 100);
    reparse.is_reparse_point = true;
    let mut dir = FileSnapshot::from_path(PathBuf::from(r"C:\Users\Alice\Inbox\Sub"), 0, 100);
    dir.is_dir = true;
    let temp =
        FileSnapshot::from_path(PathBuf::from(r"C:\Users\Alice\Inbox\a.crdownload"), 10, 100);
    let valid = FileSnapshot::from_path(PathBuf::from(r"C:\Users\Alice\Inbox\real.txt"), 10, 100);

    let report = plan_folder_run(
        &config,
        &f,
        &[symlink, reparse, dir, temp, valid],
        no_existing_paths,
        ctx(),
        SimulationOptions::live(),
    )?;

    assert_eq!(report.planned_actions.len(), 1);
    assert_eq!(
        report.planned_actions[0].source_path,
        PathBuf::from(r"C:\Users\Alice\Inbox\real.txt")
    );
    assert_eq!(report.skipped_files.len(), 4);
    assert!(report
        .skipped_files
        .iter()
        .any(|s| s.reason == SkipReason::SymlinkOrReparsePoint));
    assert!(report
        .skipped_files
        .iter()
        .any(|s| s.reason == SkipReason::TempDownloadExtension));
    assert!(report
        .skipped_files
        .iter()
        .any(|s| s.reason == SkipReason::Directory));
    Ok(())
}

#[test]
fn evaluator_handles_and_or_and_all_condition_types() -> Result<(), CoreError> {
    let file = FileSnapshot {
        path: PathBuf::from(r"C:\Users\Alice\Inbox\2026\Factura_José_100.PDF"),
        file_name: OsString::from("Factura_José_100.PDF"),
        relative_path: Some(PathBuf::from(r"2026\Factura_José_100.PDF")),
        size_bytes: 2 * 1_048_576,
        modified_unix_secs: ctx().now_unix_secs - (10 * 86_400 + 3600),
        is_dir: false,
        is_symlink: false,
        is_reparse_point: false,
    };

    let and_rule = Rule {
        id: "and_match".to_owned(),
        name: "Invoices".to_owned(),
        enabled: true,
        folder_ids: Vec::new(),
        priority: 1,
        match_mode: MatchMode::And,
        conditions: vec![
            Condition::Extension {
                values: vec![".pdf".to_owned()],
                negate: false,
            },
            Condition::NameText {
                operator: TextOperator::Contains,
                value: "josé".to_owned(),
                case_sensitive: false,
                negate: false,
            },
            Condition::Glob {
                pattern: "2026/Factura_*.pdf".to_owned(),
                case_sensitive: false,
                negate: false,
            },
            Condition::Regex {
                pattern: r"^Factura_.*_\d{3}\.pdf$".to_owned(),
                case_sensitive: false,
                negate: false,
            },
            Condition::Size {
                operator: ComparisonOperator::GreaterOrEqual,
                value: 2,
                unit: SizeUnit::Megabytes,
            },
            Condition::AgeDays {
                operator: ComparisonOperator::Equal,
                days: 10,
            },
        ],
        action: RuleAction::Trash,
        stop_on_match: true,
    };
    assert!(evaluate_rule(&and_rule, &file, ctx())?);

    let mut failing_and = and_rule.clone();
    failing_and.conditions.push(Condition::Size {
        operator: ComparisonOperator::GreaterThan,
        value: 2,
        unit: SizeUnit::Megabytes,
    });
    assert!(!evaluate_rule(&failing_and, &file, ctx())?);

    let mut or_rule = failing_and;
    or_rule.match_mode = MatchMode::Or;
    assert!(evaluate_rule(&or_rule, &file, ctx())?);

    let empty_rule = rule("empty", 1, Vec::new(), RuleAction::Trash);
    assert!(!evaluate_rule(&empty_rule, &file, ctx())?);

    let mut future_file = file;
    future_file.modified_unix_secs = ctx().now_unix_secs + 50_000;
    let age_zero_rule = rule(
        "age0",
        1,
        vec![Condition::AgeDays {
            operator: ComparisonOperator::Equal,
            days: 0,
        }],
        RuleAction::Trash,
    );
    assert!(evaluate_rule(&age_zero_rule, &future_file, ctx())?);

    Ok(())
}

#[test]
fn evaluator_supports_compound_extensions_and_negation() -> Result<(), CoreError> {
    let tar_gz = FileSnapshot::from_path(
        PathBuf::from(r"C:\Users\Alice\Inbox\backup.TAR.GZ"),
        512,
        ctx().now_unix_secs,
    );
    let r = rule(
        "archives",
        1,
        vec![Condition::Extension {
            values: vec!["tar.gz".to_owned()],
            negate: false,
        }],
        RuleAction::Trash,
    );
    assert!(evaluate_rule(&r, &tar_gz, ctx())?);

    let not_pdf = rule(
        "not_pdf",
        1,
        vec![Condition::Extension {
            values: vec!["pdf".to_owned()],
            negate: true,
        }],
        RuleAction::Trash,
    );
    assert!(evaluate_rule(&not_pdf, &tar_gz, ctx())?);
    Ok(())
}

#[test]
fn templates_render_dates_special_chars_and_extensionless_files() -> Result<(), CoreError> {
    let epoch = civil_date_from_unix(0, 0);
    assert_eq!((epoch.year, epoch.month, epoch.day), (1970, 1, 1));
    let leap = civil_date_from_unix(1_709_164_800, 0);
    assert_eq!((leap.year, leap.month, leap.day), (2024, 2, 29));

    let f = folder("inbox", "Inbox", r"C:\Users\Alice\Inbox", false);
    let r = rule(
        "organize",
        1,
        vec![Condition::Size {
            operator: ComparisonOperator::GreaterOrEqual,
            value: 0,
            unit: SizeUnit::Bytes,
        }],
        RuleAction::Move {
            destination_dir: PathBuf::from(r"D:\Sorted\{year}\{month}"),
            rename_template: Some("{year}-{month}-{day}_{name}.{ext}".to_owned()),
        },
    );
    let config = RulesConfig {
        schema_version: CURRENT_SCHEMA_VERSION,
        global_paused: false,
        watched_folders: vec![f.clone()],
        rules: vec![r],
    };

    let ts = 1_795_900_800;
    let special = FileSnapshot::from_path(
        PathBuf::from(r"C:\Users\Alice\Inbox\📸 Vacaciones (España) #1 [2026] & más.jpg"),
        120,
        ts,
    );
    let extensionless =
        FileSnapshot::from_path(PathBuf::from(r"C:\Users\Alice\Inbox\README"), 64, ts);
    let dotfile =
        FileSnapshot::from_path(PathBuf::from(r"C:\Users\Alice\Inbox\.gitignore"), 32, ts);

    let report = plan_folder_run(
        &config,
        &f,
        &[special, extensionless, dotfile],
        no_existing_paths,
        EvaluationContext {
            now_unix_secs: ts,
            utc_offset_secs: -5 * 3600,
        },
        SimulationOptions::dry_run(),
    )?;

    assert_eq!(report.planned_actions.len(), 3);
    let dests: Vec<PathBuf> = report
        .planned_actions
        .iter()
        .filter_map(|a| a.destination_path.clone())
        .collect();
    assert!(dests.contains(&PathBuf::from(
        r"D:\Sorted\2026\11\2026-11-28_📸 Vacaciones (España) #1 [2026] & más.jpg"
    )));
    assert!(dests.contains(&PathBuf::from(r"D:\Sorted\2026\11\2026-11-28_README")));
    assert!(dests.contains(&PathBuf::from(r"D:\Sorted\2026\11\2026-11-28_.gitignore")));
    Ok(())
}

#[test]
fn template_blocks_dynamic_protected_path_expansion() -> Result<(), CoreError> {
    let f = folder("inbox", "Inbox", r"C:\Users\Alice\Inbox", false);
    let r = rule(
        "dynamic_dir",
        1,
        vec![Condition::Extension {
            values: vec!["txt".to_owned()],
            negate: false,
        }],
        RuleAction::Move {
            destination_dir: PathBuf::from(r"C:\Users\Alice\Sorted\{name}"),
            rename_template: None,
        },
    );
    let config = RulesConfig {
        schema_version: CURRENT_SCHEMA_VERSION,
        global_paused: false,
        watched_folders: vec![f.clone()],
        rules: vec![r],
    };
    let tricky = FileSnapshot::from_path(
        PathBuf::from(r"C:\Users\Alice\Inbox\AppData.txt"),
        10,
        ctx().now_unix_secs,
    );
    let report = plan_folder_run(
        &config,
        &f,
        &[tricky],
        no_existing_paths,
        ctx(),
        SimulationOptions::dry_run(),
    )?;
    assert!(report.planned_actions.is_empty());
    assert_eq!(report.skipped_files.len(), 1);
    assert!(matches!(
        report.skipped_files[0].reason,
        SkipReason::BlockedDestination { .. }
    ));

    let dynamic_cycle = RulesConfig {
        schema_version: CURRENT_SCHEMA_VERSION,
        global_paused: false,
        watched_folders: vec![f],
        rules: vec![rule(
            "ancestor_tpl",
            1,
            vec![Condition::Extension {
                values: vec!["txt".to_owned()],
                negate: false,
            }],
            RuleAction::Move {
                destination_dir: PathBuf::from(r"C:\Users\Alice\{name}"),
                rename_template: None,
            },
        )],
    };
    assert!(matches!(
        detect_rule_cycles(&dynamic_cycle),
        Err(CoreError::RuleCycleDetected { .. })
    ));
    Ok(())
}

#[test]
fn template_validation_rejects_invalid_placeholders_and_separators() {
    let bad_placeholder = rule(
        "bad1",
        1,
        vec![Condition::Extension {
            values: vec!["txt".to_owned()],
            negate: false,
        }],
        RuleAction::Rename {
            template: "{unknown}_{name}.{ext}".to_owned(),
        },
    );
    let bad_sep = rule(
        "bad2",
        1,
        vec![Condition::Extension {
            values: vec!["txt".to_owned()],
            negate: false,
        }],
        RuleAction::Rename {
            template: r"..\{name}.{ext}".to_owned(),
        },
    );
    let cfg1 = RulesConfig {
        schema_version: CURRENT_SCHEMA_VERSION,
        global_paused: false,
        watched_folders: vec![folder("f", "F", r"C:\Users\Alice\Inbox", false)],
        rules: vec![bad_placeholder],
    };
    let cfg2 = RulesConfig {
        schema_version: CURRENT_SCHEMA_VERSION,
        global_paused: false,
        watched_folders: vec![folder("f", "F", r"C:\Users\Alice\Inbox", false)],
        rules: vec![bad_sep],
    };
    assert!(matches!(
        validate_config(&cfg1),
        Err(CoreError::InvalidTemplate { .. })
    ));
    assert!(matches!(
        validate_config(&cfg2),
        Err(CoreError::InvalidTemplate { .. })
    ));
}

#[test]
fn collision_resolution_generates_incremental_suffixes() -> Result<(), CoreError> {
    let mut existing = HashSet::new();
    existing.insert(PathBuf::from(r"D:\Sorted\archivo.pdf"));
    existing.insert(PathBuf::from(r"D:\Sorted\archivo (1).pdf"));
    existing.insert(PathBuf::from(r"D:\Sorted\archivo (2).pdf"));
    existing.insert(PathBuf::from(r"D:\Sorted\README"));
    existing.insert(PathBuf::from(r"D:\Sorted\.gitignore"));

    let resolved_pdf = resolve_collision(Path::new(r"D:\Sorted\archivo.pdf"), |p| {
        existing.contains(p)
    })?;
    assert_eq!(resolved_pdf, PathBuf::from(r"D:\Sorted\archivo (3).pdf"));

    let resolved_no_ext =
        resolve_collision(Path::new(r"D:\Sorted\README"), |p| existing.contains(p))?;
    assert_eq!(resolved_no_ext, PathBuf::from(r"D:\Sorted\README (1)"));

    let resolved_dot =
        resolve_collision(Path::new(r"D:\Sorted\.gitignore"), |p| existing.contains(p))?;
    assert_eq!(resolved_dot, PathBuf::from(r"D:\Sorted\.gitignore (1)"));

    Ok(())
}

#[test]
fn dry_run_resolves_in_batch_and_case_insensitive_collisions() -> Result<(), CoreError> {
    let f = folder("inbox", "Inbox", r"C:\Users\Alice\Inbox", true);
    let r = rule(
        "flatten",
        1,
        vec![Condition::Extension {
            values: vec!["pdf".to_owned()],
            negate: false,
        }],
        RuleAction::Move {
            destination_dir: PathBuf::from(r"D:\Sorted"),
            rename_template: Some("invoice.{ext}".to_owned()),
        },
    );
    let config = RulesConfig {
        schema_version: CURRENT_SCHEMA_VERSION,
        global_paused: false,
        watched_folders: vec![f.clone()],
        rules: vec![r],
    };

    let f1 = FileSnapshot::from_path(
        PathBuf::from(r"C:\Users\Alice\Inbox\a\One.PDF"),
        100,
        ctx().now_unix_secs,
    );
    let f2 = FileSnapshot::from_path(
        PathBuf::from(r"C:\Users\Alice\Inbox\b\Two.pdf"),
        200,
        ctx().now_unix_secs,
    );
    let f3 = FileSnapshot::from_path(
        PathBuf::from(r"C:\Users\Alice\Inbox\c\Three.pdf"),
        300,
        ctx().now_unix_secs,
    );

    let report = plan_folder_run(
        &config,
        &f,
        &[f1, f2, f3],
        no_existing_paths,
        ctx(),
        SimulationOptions::dry_run(),
    )?;

    assert_eq!(report.planned_actions.len(), 3);
    assert_eq!(
        report.planned_actions[0].destination_path,
        Some(PathBuf::from(r"D:\Sorted\invoice.PDF"))
    );
    assert!(!report.planned_actions[0].collision_resolved);
    assert_eq!(
        report.planned_actions[1].destination_path,
        Some(PathBuf::from(r"D:\Sorted\invoice (1).pdf"))
    );
    assert!(report.planned_actions[1].collision_resolved);
    assert_eq!(
        report.planned_actions[2].destination_path,
        Some(PathBuf::from(r"D:\Sorted\invoice (2).pdf"))
    );
    assert!(report.planned_actions[2].collision_resolved);
    Ok(())
}

#[test]
fn self_path_move_skips_instead_of_renaming_to_suffix_and_case_rename_works(
) -> Result<(), CoreError> {
    let f = folder("inbox", "Inbox", r"C:\Users\Alice\Inbox", false);
    let r = rule(
        "normalize_case",
        1,
        vec![Condition::Extension {
            values: vec!["txt".to_owned()],
            negate: false,
        }],
        RuleAction::Rename {
            template: "notes.txt".to_owned(),
        },
    );
    let config = RulesConfig {
        schema_version: CURRENT_SCHEMA_VERSION,
        global_paused: false,
        watched_folders: vec![f.clone()],
        rules: vec![r],
    };

    let same = FileSnapshot::from_path(
        PathBuf::from(r"C:\Users\Alice\Inbox\notes.txt"),
        10,
        ctx().now_unix_secs,
    );
    let report_same = plan_folder_run(
        &config,
        &f,
        &[same],
        |p| {
            NormalizedWindowsPath::parse(p).ok()
                == NormalizedWindowsPath::parse(Path::new(r"C:\Users\Alice\Inbox\notes.txt")).ok()
        },
        ctx(),
        SimulationOptions::dry_run(),
    )?;
    assert!(report_same.planned_actions.is_empty());
    assert_eq!(
        report_same.skipped_files[0].reason,
        SkipReason::DestinationUnchanged
    );

    let upper = FileSnapshot::from_path(
        PathBuf::from(r"C:\Users\Alice\Inbox\NOTES.TXT"),
        10,
        ctx().now_unix_secs,
    );
    let report_case = plan_folder_run(
        &config,
        &f,
        &[upper],
        |p| {
            NormalizedWindowsPath::parse(p).ok()
                == NormalizedWindowsPath::parse(Path::new(r"C:\Users\Alice\Inbox\NOTES.TXT")).ok()
        },
        ctx(),
        SimulationOptions::dry_run(),
    )?;
    assert_eq!(report_case.planned_actions.len(), 1);
    assert_eq!(
        report_case.planned_actions[0].destination_path,
        Some(PathBuf::from(r"C:\Users\Alice\Inbox\notes.txt"))
    );
    assert!(!report_case.planned_actions[0].collision_resolved);
    Ok(())
}

#[test]
fn cycle_detection_blocks_direct_indirect_and_recursive_loops() -> Result<(), CoreError> {
    let mut r_ab = rule(
        "ab",
        1,
        vec![Condition::Extension {
            values: vec!["pdf".to_owned()],
            negate: false,
        }],
        RuleAction::Move {
            destination_dir: PathBuf::from(r"D:\FolderB"),
            rename_template: None,
        },
    );
    r_ab.folder_ids = vec!["a".to_owned()];

    let mut r_bc = rule(
        "bc",
        1,
        vec![Condition::Extension {
            values: vec!["pdf".to_owned()],
            negate: false,
        }],
        RuleAction::Copy {
            destination_dir: PathBuf::from(r"D:\FolderC"),
            rename_template: None,
        },
    );
    r_bc.folder_ids = vec!["b".to_owned()];

    let mut r_ca = rule(
        "ca",
        1,
        vec![Condition::Extension {
            values: vec!["pdf".to_owned()],
            negate: false,
        }],
        RuleAction::Move {
            destination_dir: PathBuf::from(r"D:\FolderA"),
            rename_template: None,
        },
    );
    r_ca.folder_ids = vec!["c".to_owned()];

    let base_config = RulesConfig {
        schema_version: CURRENT_SCHEMA_VERSION,
        global_paused: false,
        watched_folders: vec![
            folder("a", "A", r"D:\FolderA", false),
            folder("b", "B", r"D:\FolderB", false),
            folder("c", "C", r"D:\FolderC", false),
        ],
        rules: vec![r_ab, r_bc],
    };
    detect_rule_cycles(&base_config)?;

    let err = validate_rule_save(&base_config, r_ca.clone());
    assert!(matches!(err, Err(CoreError::RuleCycleDetected { .. })));

    let mut disabled_ca = r_ca;
    disabled_ca.enabled = false;
    let saved_disabled = validate_rule_save(&base_config, disabled_ca)?;
    assert_eq!(saved_disabled.rules.len(), 3);

    let recursive_self = RulesConfig {
        schema_version: CURRENT_SCHEMA_VERSION,
        global_paused: false,
        watched_folders: vec![folder("dl", "Downloads", r"C:\Users\Alice\Downloads", true)],
        rules: vec![rule(
            "sort_year",
            1,
            vec![Condition::Extension {
                values: vec!["jpg".to_owned()],
                negate: false,
            }],
            RuleAction::Move {
                destination_dir: PathBuf::from(r"C:\Users\Alice\Downloads\{year}"),
                rename_template: None,
            },
        )],
    };
    assert!(matches!(
        detect_rule_cycles(&recursive_self),
        Err(CoreError::RuleCycleDetected { .. })
    ));

    let non_recursive_subfolder = RulesConfig {
        schema_version: CURRENT_SCHEMA_VERSION,
        global_paused: false,
        watched_folders: vec![folder(
            "dl",
            "Downloads",
            r"C:\Users\Alice\Downloads",
            false,
        )],
        rules: vec![rule(
            "sort_year",
            1,
            vec![Condition::Extension {
                values: vec!["jpg".to_owned()],
                negate: false,
            }],
            RuleAction::Move {
                destination_dir: PathBuf::from(r"C:\Users\Alice\Downloads\{year}"),
                rename_template: None,
            },
        )],
    };
    detect_rule_cycles(&non_recursive_subfolder)?;

    let recursive_sub_cycle = RulesConfig {
        schema_version: CURRENT_SCHEMA_VERSION,
        global_paused: false,
        watched_folders: vec![
            folder("a", "A", r"D:\FolderA", false),
            folder("b", "B", r"D:\FolderB", true),
        ],
        rules: vec![
            Rule {
                folder_ids: vec!["a".to_owned()],
                ..rule(
                    "to_b_sub",
                    1,
                    vec![Condition::Extension {
                        values: vec!["txt".to_owned()],
                        negate: false,
                    }],
                    RuleAction::Move {
                        destination_dir: PathBuf::from(r"D:\FolderB\Sub"),
                        rename_template: None,
                    },
                )
            },
            Rule {
                folder_ids: vec!["b".to_owned()],
                ..rule(
                    "back_to_a",
                    1,
                    vec![Condition::Extension {
                        values: vec!["txt".to_owned()],
                        negate: false,
                    }],
                    RuleAction::Move {
                        destination_dir: PathBuf::from(r"D:\FolderA"),
                        rename_template: None,
                    },
                )
            },
        ],
    };
    assert!(matches!(
        detect_rule_cycles(&recursive_sub_cycle),
        Err(CoreError::RuleCycleDetected { .. })
    ));

    Ok(())
}

#[test]
fn priority_and_stop_on_match_control_execution_order() -> Result<(), CoreError> {
    let f = folder("inbox", "Inbox", r"C:\Users\Alice\Inbox", false);
    let mut copy_backup = rule(
        "copy_first",
        1,
        vec![Condition::Extension {
            values: vec!["pdf".to_owned()],
            negate: false,
        }],
        RuleAction::Copy {
            destination_dir: PathBuf::from(r"D:\Backup"),
            rename_template: None,
        },
    );
    copy_backup.stop_on_match = false;

    let mut rename_in_place = rule(
        "rename_second",
        2,
        vec![Condition::Extension {
            values: vec!["pdf".to_owned()],
            negate: false,
        }],
        RuleAction::Rename {
            template: "ARCHIVED_{name}.{ext}".to_owned(),
        },
    );
    rename_in_place.stop_on_match = false;

    let move_after_rename = rule(
        "move_third",
        3,
        vec![Condition::NameText {
            operator: TextOperator::StartsWith,
            value: "ARCHIVED_".to_owned(),
            case_sensitive: true,
            negate: false,
        }],
        RuleAction::Move {
            destination_dir: PathBuf::from(r"D:\Archive"),
            rename_template: None,
        },
    );

    let config = RulesConfig {
        schema_version: CURRENT_SCHEMA_VERSION,
        global_paused: true,
        watched_folders: vec![f.clone()],
        rules: vec![move_after_rename, rename_in_place, copy_backup],
    };

    let sample = FileSnapshot::from_path(
        PathBuf::from(r"C:\Users\Alice\Inbox\doc.pdf"),
        42,
        ctx().now_unix_secs,
    );

    let paused_report = plan_folder_run(
        &config,
        &f,
        std::slice::from_ref(&sample),
        no_existing_paths,
        ctx(),
        SimulationOptions::live(),
    )?;
    assert!(paused_report.planned_actions.is_empty());
    assert_eq!(paused_report.skipped_files[0].reason, SkipReason::Paused);

    let dry_report = plan_folder_run(
        &config,
        &f,
        &[sample],
        no_existing_paths,
        ctx(),
        SimulationOptions::dry_run(),
    )?;
    assert_eq!(dry_report.planned_actions.len(), 3);
    assert_eq!(
        dry_report.planned_actions[0].action_kind,
        PlannedActionKind::Copy
    );
    assert_eq!(
        dry_report.planned_actions[0].destination_path,
        Some(PathBuf::from(r"D:\Backup\doc.pdf"))
    );
    assert_eq!(
        dry_report.planned_actions[1].action_kind,
        PlannedActionKind::Rename
    );
    assert_eq!(
        dry_report.planned_actions[1].destination_path,
        Some(PathBuf::from(r"C:\Users\Alice\Inbox\ARCHIVED_doc.pdf"))
    );
    assert_eq!(
        dry_report.planned_actions[2].action_kind,
        PlannedActionKind::Move
    );
    assert_eq!(
        dry_report.planned_actions[2].source_path,
        PathBuf::from(r"C:\Users\Alice\Inbox\ARCHIVED_doc.pdf")
    );
    assert_eq!(
        dry_report.planned_actions[2].destination_path,
        Some(PathBuf::from(r"D:\Archive\ARCHIVED_doc.pdf"))
    );
    Ok(())
}

#[cfg(windows)]
#[test]
fn non_utf8_lone_surrogate_os_strings_do_not_panic() -> Result<(), CoreError> {
    use std::os::windows::ffi::OsStringExt;

    let raw_name = OsString::from_wide(&[
        0xD800,
        u16::from(b'_'),
        u16::from(b'd'),
        u16::from(b'o'),
        u16::from(b'c'),
        u16::from(b'.'),
        u16::from(b't'),
        u16::from(b'x'),
        u16::from(b't'),
    ]);
    let mut full_path = PathBuf::from(r"C:\Users\Alice\Inbox");
    full_path.push(&raw_name);

    let snapshot = FileSnapshot {
        path: full_path.clone(),
        file_name: raw_name,
        relative_path: None,
        size_bytes: 128,
        modified_unix_secs: ctx().now_unix_secs,
        is_dir: false,
        is_symlink: false,
        is_reparse_point: false,
    };

    let f = folder("inbox", "Inbox", r"C:\Users\Alice\Inbox", false);
    let r = rule(
        "non_utf8_rename",
        1,
        vec![Condition::Extension {
            values: vec!["txt".to_owned()],
            negate: false,
        }],
        RuleAction::Move {
            destination_dir: PathBuf::from(r"D:\Sorted"),
            rename_template: Some("{year}_{name}.{ext}".to_owned()),
        },
    );
    let config = RulesConfig {
        schema_version: CURRENT_SCHEMA_VERSION,
        global_paused: false,
        watched_folders: vec![f.clone()],
        rules: vec![r],
    };

    let mut expected_name = OsString::from("2026_");
    expected_name.push(OsString::from_wide(&[
        0xD800,
        u16::from(b'_'),
        u16::from(b'd'),
        u16::from(b'o'),
        u16::from(b'c'),
        u16::from(b'.'),
        u16::from(b't'),
        u16::from(b'x'),
        u16::from(b't'),
    ]));
    let expected_dest = PathBuf::from(r"D:\Sorted").join(&expected_name);

    let report = plan_folder_run(
        &config,
        &f,
        &[snapshot],
        |p| p == expected_dest.as_path(),
        ctx(),
        SimulationOptions::dry_run(),
    )?;

    assert_eq!(report.planned_actions.len(), 1);
    assert!(report.planned_actions[0].collision_resolved);
    let mut expected_collided = OsString::from("2026_");
    expected_collided.push(OsString::from_wide(&[
        0xD800,
        u16::from(b'_'),
        u16::from(b'd'),
        u16::from(b'o'),
        u16::from(b'c'),
    ]));
    expected_collided.push(" (1).txt");
    assert_eq!(
        report.planned_actions[0].destination_path,
        Some(PathBuf::from(r"D:\Sorted").join(expected_collided))
    );
    Ok(())
}

#[test]
fn validation_catches_bad_patterns_duplicates_overflow_and_unknown_refs() {
    let valid_folder = folder("inbox", "Inbox", r"C:\Users\Alice\Inbox", false);

    let dup_folders = RulesConfig {
        schema_version: CURRENT_SCHEMA_VERSION,
        global_paused: false,
        watched_folders: vec![valid_folder.clone(), valid_folder.clone()],
        rules: Vec::new(),
    };
    assert!(matches!(
        validate_config(&dup_folders),
        Err(CoreError::DuplicateFolderId(_))
    ));

    let dup_rules = RulesConfig {
        schema_version: CURRENT_SCHEMA_VERSION,
        global_paused: false,
        watched_folders: vec![valid_folder.clone()],
        rules: vec![
            rule("r1", 1, Vec::new(), RuleAction::Trash),
            rule("r1", 2, Vec::new(), RuleAction::Trash),
        ],
    };
    assert!(matches!(
        validate_config(&dup_rules),
        Err(CoreError::DuplicateRuleId(_))
    ));

    let unknown_ref = RulesConfig {
        schema_version: CURRENT_SCHEMA_VERSION,
        global_paused: false,
        watched_folders: vec![valid_folder.clone()],
        rules: vec![Rule {
            folder_ids: vec!["missing".to_owned()],
            ..rule("r1", 1, Vec::new(), RuleAction::Trash)
        }],
    };
    assert!(matches!(
        validate_config(&unknown_ref),
        Err(CoreError::UnknownFolderReference { .. })
    ));

    let bad_regex = RulesConfig {
        schema_version: CURRENT_SCHEMA_VERSION,
        global_paused: false,
        watched_folders: vec![valid_folder.clone()],
        rules: vec![rule(
            "bad_rx",
            1,
            vec![Condition::Regex {
                pattern: "[unclosed".to_owned(),
                case_sensitive: false,
                negate: false,
            }],
            RuleAction::Trash,
        )],
    };
    assert!(matches!(
        validate_config(&bad_regex),
        Err(CoreError::InvalidRegexPattern { .. })
    ));

    let bad_glob = RulesConfig {
        schema_version: CURRENT_SCHEMA_VERSION,
        global_paused: false,
        watched_folders: vec![valid_folder.clone()],
        rules: vec![rule(
            "bad_glob",
            1,
            vec![Condition::Glob {
                pattern: "[invalid".to_owned(),
                case_sensitive: false,
                negate: false,
            }],
            RuleAction::Trash,
        )],
    };
    assert!(matches!(
        validate_config(&bad_glob),
        Err(CoreError::InvalidGlobPattern { .. })
    ));

    let overflow_size = RulesConfig {
        schema_version: CURRENT_SCHEMA_VERSION,
        global_paused: false,
        watched_folders: vec![valid_folder],
        rules: vec![rule(
            "huge",
            1,
            vec![Condition::Size {
                operator: ComparisonOperator::GreaterThan,
                value: u64::MAX,
                unit: SizeUnit::Gigabytes,
            }],
            RuleAction::Trash,
        )],
    };
    assert!(matches!(
        validate_config(&overflow_size),
        Err(CoreError::SizeOverflow { .. })
    ));
}

#[test]
fn audit_copy_cycles_rename_separators_and_lossy_report_json() -> Result<(), CoreError> {
    let f_non_rec = folder("inbox", "Inbox", r"C:\Users\Alice\Inbox", false);
    let copy_same_folder = RulesConfig {
        schema_version: CURRENT_SCHEMA_VERSION,
        global_paused: false,
        watched_folders: vec![f_non_rec.clone()],
        rules: vec![rule(
            "copy_self",
            1,
            vec![Condition::Extension {
                values: vec!["pdf".to_owned()],
                negate: false,
            }],
            RuleAction::Copy {
                destination_dir: PathBuf::from(r"C:\Users\Alice\Inbox"),
                rename_template: None,
            },
        )],
    };
    assert!(matches!(
        detect_rule_cycles(&copy_same_folder),
        Err(CoreError::RuleCycleDetected { .. })
    ));

    let f_rec = folder("inbox", "Inbox", r"C:\Users\Alice\Inbox", true);
    let copy_recursive_sub = RulesConfig {
        schema_version: CURRENT_SCHEMA_VERSION,
        global_paused: false,
        watched_folders: vec![f_rec],
        rules: vec![rule(
            "copy_sub",
            1,
            vec![Condition::Extension {
                values: vec!["pdf".to_owned()],
                negate: false,
            }],
            RuleAction::Copy {
                destination_dir: PathBuf::from(r"C:\Users\Alice\Inbox\Backups"),
                rename_template: None,
            },
        )],
    };
    assert!(matches!(
        detect_rule_cycles(&copy_recursive_sub),
        Err(CoreError::RuleCycleDetected { .. })
    ));

    let copy_watched_sub_only_src = RulesConfig {
        schema_version: CURRENT_SCHEMA_VERSION,
        global_paused: false,
        watched_folders: vec![
            f_non_rec.clone(),
            folder("sub", "Sub", r"C:\Users\Alice\Inbox\Sub", false),
        ],
        rules: vec![Rule {
            folder_ids: vec!["inbox".to_owned()],
            ..rule(
                "copy_to_sub",
                1,
                vec![Condition::Extension {
                    values: vec!["pdf".to_owned()],
                    negate: false,
                }],
                RuleAction::Copy {
                    destination_dir: PathBuf::from(r"C:\Users\Alice\Inbox\Sub"),
                    rename_template: None,
                },
            )
        }],
    };
    assert!(matches!(
        detect_rule_cycles(&copy_watched_sub_only_src),
        Err(CoreError::RuleCycleDetected { .. })
    ));

    for bad_rename in ["sub/file.txt", r"sub\file.txt", r"{year}\{name}.{ext}"] {
        let bad_cfg = RulesConfig {
            schema_version: CURRENT_SCHEMA_VERSION,
            global_paused: false,
            watched_folders: vec![f_non_rec.clone()],
            rules: vec![rule(
                "bad_sep",
                1,
                vec![Condition::Extension {
                    values: vec!["txt".to_owned()],
                    negate: false,
                }],
                RuleAction::Rename {
                    template: bad_rename.to_owned(),
                },
            )],
        };
        assert!(matches!(
            validate_config(&bad_cfg),
            Err(CoreError::InvalidTemplate { .. })
        ));
    }

    let ok_cfg = RulesConfig {
        schema_version: CURRENT_SCHEMA_VERSION,
        global_paused: false,
        watched_folders: vec![f_non_rec.clone()],
        rules: vec![rule(
            "ok",
            1,
            vec![Condition::Extension {
                values: vec!["txt".to_owned()],
                negate: false,
            }],
            RuleAction::Trash,
        )],
    };
    let report = plan_folder_run(
        &ok_cfg,
        &f_non_rec,
        &[FileSnapshot::from_path(
            PathBuf::from(r"C:\Users\Alice\Inbox\a.txt"),
            10,
            ctx().now_unix_secs,
        )],
        no_existing_paths,
        ctx(),
        SimulationOptions::dry_run(),
    )?;
    let serialized = serde_json::to_string(&report)?;
    assert!(serialized.contains("\"action_kind\":\"trash\""));
    assert!(serialized.contains("\"scanned_files\":1"));

    Ok(())
}
