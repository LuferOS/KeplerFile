#![deny(clippy::unwrap_used)]
#![deny(clippy::expect_used)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use keplerfile_core::{
    export_rules_json, Condition, MatchMode, Rule, RuleAction, RulesConfig, WatchedFolder,
    CURRENT_SCHEMA_VERSION,
};
use tempfile::{Builder, TempDir};

fn create_sandbox_tempdir() -> Result<TempDir, Box<dyn std::error::Error>> {
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("target")
        .join("test_sandbox");
    fs::create_dir_all(&base)?;
    Ok(Builder::new().prefix("kf_cli_").tempdir_in(base)?)
}

fn keplerfile_bin() -> &'static str {
    env!("CARGO_BIN_EXE_keplerfile-cli")
}

fn write_test_config(
    config_path: &Path,
    inbox: &Path,
    archive: &Path,
) -> Result<(), Box<dyn std::error::Error>> {
    let config = RulesConfig {
        watched_folders: vec![WatchedFolder {
            id: "inbox".to_owned(),
            name: "Inbox".to_owned(),
            path: inbox.to_path_buf(),
            enabled: true,
            recursive: false,
            exclusions: Vec::new(),
            organization_override: None,
        }],
        rules: vec![Rule {
            id: "move_pdfs".to_owned(),
            name: "Move PDFs".to_owned(),
            enabled: true,
            folder_ids: vec!["inbox".to_owned()],
            priority: 1,
            match_mode: MatchMode::And,
            conditions: vec![Condition::Extension {
                values: vec!["pdf".to_owned()],
                negate: false,
            }],
            action: RuleAction::Move {
                destination_dir: archive.to_path_buf(),
                rename_template: None,
            },
            stop_on_match: true,
        }],
        ..RulesConfig::default()
    };
    fs::write(config_path, export_rules_json(&config)?)?;
    Ok(())
}

#[test]
fn cli_validate_dry_run_run_once_history_and_undo_end_to_end(
) -> Result<(), Box<dyn std::error::Error>> {
    let tmp = create_sandbox_tempdir()?;
    let inbox = tmp.path().join("inbox");
    let archive = tmp.path().join("archive");
    let config_path = tmp.path().join("rules.json");
    let db_path = tmp.path().join("history.db");
    fs::create_dir_all(&inbox)?;
    fs::create_dir_all(&archive)?;

    let sample_pdf = inbox.join("statement.pdf");
    let second_pdf = inbox.join("receipt.pdf");
    fs::write(&sample_pdf, b"pdf-one")?;
    fs::write(&second_pdf, b"pdf-two")?;

    write_test_config(&config_path, &inbox, &archive)?;

    let validate_out = Command::new(keplerfile_bin())
        .args(["--config"])
        .arg(&config_path)
        .args(["validate", "--json"])
        .output()?;
    assert!(validate_out.status.success());
    let validate_json: serde_json::Value = serde_json::from_slice(&validate_out.stdout)?;
    assert_eq!(validate_json["valid"], true);
    assert_eq!(validate_json["schema_version"], CURRENT_SCHEMA_VERSION);

    let dry_table = Command::new(keplerfile_bin())
        .args(["--config"])
        .arg(&config_path)
        .args(["dry-run"])
        .output()?;
    assert!(dry_table.status.success());
    let dry_stdout = String::from_utf8_lossy(&dry_table.stdout);
    assert!(dry_stdout.contains("Move PDFs"));
    assert!(sample_pdf.exists());
    assert!(!archive.join("statement.pdf").exists());

    let dry_json_out = Command::new(keplerfile_bin())
        .args(["--config"])
        .arg(&config_path)
        .args(["dry-run", "--folder", "inbox", "--json"])
        .output()?;
    assert!(dry_json_out.status.success());
    let dry_reports: serde_json::Value = serde_json::from_slice(&dry_json_out.stdout)?;
    assert_eq!(
        dry_reports[0]["planned_actions"].as_array().map(Vec::len),
        Some(2)
    );

    let run_out = Command::new(keplerfile_bin())
        .args(["--config"])
        .arg(&config_path)
        .args(["--db"])
        .arg(&db_path)
        .args(["run-once", "--json"])
        .output()?;
    assert!(run_out.status.success());
    assert!(!sample_pdf.exists());
    assert!(archive.join("statement.pdf").exists());
    assert!(archive.join("receipt.pdf").exists());

    let history_out = Command::new(keplerfile_bin())
        .args(["--db"])
        .arg(&db_path)
        .args(["history", "--limit", "10", "--json"])
        .output()?;
    assert!(history_out.status.success());
    let history_json: serde_json::Value = serde_json::from_slice(&history_out.stdout)?;
    let entries = history_json
        .as_array()
        .ok_or("history output is not array")?;
    assert_eq!(entries.len(), 2);

    let first_entry_id = entries[0]["id"]
        .as_str()
        .ok_or("missing entry id")?
        .to_owned();
    let batch_id = entries[0]["batch_id"]
        .as_str()
        .ok_or("missing batch id")?
        .to_owned();

    let undo_entry_out = Command::new(keplerfile_bin())
        .args(["--db"])
        .arg(&db_path)
        .args(["undo", "--entry", &first_entry_id, "--json"])
        .output()?;
    assert!(
        undo_entry_out.status.success(),
        "undo --entry stderr: {}",
        String::from_utf8_lossy(&undo_entry_out.stderr)
    );

    let undo_batch_out = Command::new(keplerfile_bin())
        .args(["--db"])
        .arg(&db_path)
        .args(["undo", "--batch", &batch_id, "--json"])
        .output()?;
    assert!(
        undo_batch_out.status.success(),
        "undo --batch stderr: {}",
        String::from_utf8_lossy(&undo_batch_out.stderr)
    );
    assert!(sample_pdf.exists());
    assert!(second_pdf.exists());
    assert!(!archive.join("statement.pdf").exists());
    assert!(!archive.join("receipt.pdf").exists());

    let bad_config = tmp.path().join("bad.json");
    fs::write(&bad_config, r#"{"schema_version": 99}"#)?;
    let invalid_out = Command::new(keplerfile_bin())
        .args(["--config"])
        .arg(&bad_config)
        .args(["validate"])
        .output()?;
    assert!(!invalid_out.status.success());

    Ok(())
}
