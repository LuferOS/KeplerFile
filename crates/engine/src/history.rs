use std::path::Path;
use std::sync::{Arc, Mutex};

use keplerfile_core::PlannedActionKind;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::error::EngineError;

const CURRENT_DB_VERSION: i32 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HistoryStatus {
    Applied,
    Undone,
    ManualRecycleBin,
    Failed,
}

impl HistoryStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Applied => "applied",
            Self::Undone => "undone",
            Self::ManualRecycleBin => "manual_recycle_bin",
            Self::Failed => "failed",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, EngineError> {
        match raw {
            "applied" => Ok(Self::Applied),
            "undone" => Ok(Self::Undone),
            "manual_recycle_bin" => Ok(Self::ManualRecycleBin),
            "failed" => Ok(Self::Failed),
            other => Err(EngineError::Config(format!(
                "unknown history status '{other}'"
            ))),
        }
    }
}

pub fn action_kind_as_str(kind: PlannedActionKind) -> &'static str {
    match kind {
        PlannedActionKind::Move => "move",
        PlannedActionKind::Copy => "copy",
        PlannedActionKind::Rename => "rename",
        PlannedActionKind::Trash => "trash",
    }
}

pub fn parse_action_kind(raw: &str) -> Result<PlannedActionKind, EngineError> {
    match raw {
        "move" => Ok(PlannedActionKind::Move),
        "copy" => Ok(PlannedActionKind::Copy),
        "rename" => Ok(PlannedActionKind::Rename),
        "trash" => Ok(PlannedActionKind::Trash),
        other => Err(EngineError::Config(format!(
            "unknown action_type '{other}'"
        ))),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub id: String,
    pub batch_id: String,
    #[serde(default)]
    pub folder_id: String,
    #[serde(default)]
    pub folder_name: String,
    pub rule_id: String,
    pub rule_name: String,
    #[serde(default)]
    pub strategy_label: String,
    pub action_type: PlannedActionKind,
    pub source_path: String,
    pub dest_path: Option<String>,
    pub file_size: u64,
    pub modified_at: i64,
    pub timestamp: i64,
    pub status: HistoryStatus,
}

#[derive(Debug, Clone)]
pub struct NewHistoryEntry {
    pub id: String,
    pub batch_id: String,
    pub folder_id: String,
    pub folder_name: String,
    pub rule_id: String,
    pub rule_name: String,
    pub strategy_label: String,
    pub action_type: PlannedActionKind,
    pub source_path: String,
    pub dest_path: Option<String>,
    pub file_size: u64,
    pub modified_at: i64,
    pub timestamp: i64,
    pub status: HistoryStatus,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HistoryFilter {
    #[serde(default)]
    pub folder_id: Option<String>,
    #[serde(default)]
    pub rule_id: Option<String>,
    #[serde(default)]
    pub batch_id: Option<String>,
    #[serde(default)]
    pub status: Option<HistoryStatus>,
    #[serde(default)]
    pub action_type: Option<PlannedActionKind>,
    #[serde(default)]
    pub query: Option<String>,
    #[serde(default)]
    pub date_from: Option<i64>,
    #[serde(default)]
    pub date_to: Option<i64>,
    #[serde(default)]
    pub limit: Option<usize>,
    #[serde(default)]
    pub offset: Option<usize>,
}

#[derive(Debug, Clone)]
pub struct HistoryStore {
    conn: Arc<Mutex<Connection>>,
}

impl HistoryStore {
    pub fn open(db_path: &Path) -> Result<Self, EngineError> {
        if let Some(parent) = db_path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|source| EngineError::Io {
                    context: "creating history database directory".to_owned(),
                    path: parent.to_path_buf(),
                    source,
                })?;
            }
        }
        let mut conn = Connection::open(db_path)?;
        configure_and_migrate(&mut conn)?;
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    pub fn open_in_memory() -> Result<Self, EngineError> {
        let mut conn = Connection::open_in_memory()?;
        configure_and_migrate(&mut conn)?;
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    pub fn schema_version(&self) -> Result<i32, EngineError> {
        let guard = self
            .conn
            .lock()
            .map_err(|_| EngineError::Config("history database lock poisoned".to_owned()))?;
        let version: i32 = guard.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        Ok(version)
    }

    pub fn journal_mode(&self) -> Result<String, EngineError> {
        let guard = self
            .conn
            .lock()
            .map_err(|_| EngineError::Config("history database lock poisoned".to_owned()))?;
        let mode: String = guard.query_row("PRAGMA journal_mode", [], |row| row.get(0))?;
        Ok(mode)
    }

    pub fn checkpoint_wal(&self) -> Result<(), EngineError> {
        let guard = self
            .conn
            .lock()
            .map_err(|_| EngineError::Config("history database lock poisoned".to_owned()))?;
        guard.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
        Ok(())
    }

    pub fn record_entry(&self, entry: &NewHistoryEntry) -> Result<HistoryEntry, EngineError> {
        let mut list = self.record_batch(std::slice::from_ref(entry))?;
        list.pop().ok_or_else(|| {
            EngineError::Config("failed to return inserted history entry".to_owned())
        })
    }

    pub fn record_batch(
        &self,
        entries: &[NewHistoryEntry],
    ) -> Result<Vec<HistoryEntry>, EngineError> {
        let mut guard = self
            .conn
            .lock()
            .map_err(|_| EngineError::Config("history database lock poisoned".to_owned()))?;
        let tx = guard.transaction()?;
        let mut recorded = Vec::with_capacity(entries.len());

        {
            let mut stmt = tx.prepare(
                "INSERT INTO action_history (
                    id, batch_id, folder_id, folder_name, rule_id, rule_name, strategy_label,
                    action_type, source_path, dest_path, file_size, modified_at, timestamp, status
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            )?;

            for item in entries {
                let file_size_i64 = i64::try_from(item.file_size).unwrap_or(i64::MAX);
                stmt.execute(params![
                    item.id,
                    item.batch_id,
                    item.folder_id,
                    item.folder_name,
                    item.rule_id,
                    item.rule_name,
                    item.strategy_label,
                    action_kind_as_str(item.action_type),
                    item.source_path,
                    item.dest_path,
                    file_size_i64,
                    item.modified_at,
                    item.timestamp,
                    item.status.as_str(),
                ])?;
                recorded.push(HistoryEntry {
                    id: item.id.clone(),
                    batch_id: item.batch_id.clone(),
                    folder_id: item.folder_id.clone(),
                    folder_name: item.folder_name.clone(),
                    rule_id: item.rule_id.clone(),
                    rule_name: item.rule_name.clone(),
                    strategy_label: item.strategy_label.clone(),
                    action_type: item.action_type,
                    source_path: item.source_path.clone(),
                    dest_path: item.dest_path.clone(),
                    file_size: item.file_size,
                    modified_at: item.modified_at,
                    timestamp: item.timestamp,
                    status: item.status,
                });
            }
        }

        tx.commit()?;
        Ok(recorded)
    }

    pub fn get_entry(&self, id: &str) -> Result<Option<HistoryEntry>, EngineError> {
        let guard = self
            .conn
            .lock()
            .map_err(|_| EngineError::Config("history database lock poisoned".to_owned()))?;
        let mut stmt = guard.prepare(
            "SELECT id, batch_id, folder_id, folder_name, rule_id, rule_name, strategy_label,
                    action_type, source_path, dest_path, file_size, modified_at, timestamp, status
             FROM action_history
             WHERE id = ?1",
        )?;
        let row = stmt.query_row(params![id], map_history_row).optional()?;
        match row {
            Some(parsed) => Ok(Some(parsed?)),
            None => Ok(None),
        }
    }

    pub fn list_entries(&self, filter: &HistoryFilter) -> Result<Vec<HistoryEntry>, EngineError> {
        let guard = self
            .conn
            .lock()
            .map_err(|_| EngineError::Config("history database lock poisoned".to_owned()))?;

        let mut sql = String::from(
            "SELECT id, batch_id, folder_id, folder_name, rule_id, rule_name, strategy_label,
                    action_type, source_path, dest_path, file_size, modified_at, timestamp, status
             FROM action_history
             WHERE 1=1",
        );
        let mut values: Vec<rusqlite::types::Value> = Vec::new();

        if let Some(folder_id) = &filter.folder_id {
            if !folder_id.trim().is_empty() {
                sql.push_str(" AND folder_id = ?");
                values.push(rusqlite::types::Value::Text(folder_id.clone()));
            }
        }
        if let Some(rule_id) = &filter.rule_id {
            sql.push_str(" AND rule_id = ?");
            values.push(rusqlite::types::Value::Text(rule_id.clone()));
        }
        if let Some(batch_id) = &filter.batch_id {
            sql.push_str(" AND batch_id = ?");
            values.push(rusqlite::types::Value::Text(batch_id.clone()));
        }
        if let Some(status) = filter.status {
            sql.push_str(" AND status = ?");
            values.push(rusqlite::types::Value::Text(status.as_str().to_owned()));
        }
        if let Some(action_type) = filter.action_type {
            sql.push_str(" AND action_type = ?");
            values.push(rusqlite::types::Value::Text(
                action_kind_as_str(action_type).to_owned(),
            ));
        }
        if let Some(date_from) = filter.date_from {
            sql.push_str(" AND timestamp >= ?");
            values.push(rusqlite::types::Value::Integer(date_from));
        }
        if let Some(date_to) = filter.date_to {
            sql.push_str(" AND timestamp <= ?");
            values.push(rusqlite::types::Value::Integer(date_to));
        }
        if let Some(query) = &filter.query {
            let trimmed = query.trim();
            if !trimmed.is_empty() {
                let pattern = format!("%{trimmed}%");
                sql.push_str(
                    " AND (source_path LIKE ? OR COALESCE(dest_path, '') LIKE ? OR rule_name LIKE ? OR strategy_label LIKE ? OR folder_name LIKE ?)",
                );
                values.push(rusqlite::types::Value::Text(pattern.clone()));
                values.push(rusqlite::types::Value::Text(pattern.clone()));
                values.push(rusqlite::types::Value::Text(pattern.clone()));
                values.push(rusqlite::types::Value::Text(pattern.clone()));
                values.push(rusqlite::types::Value::Text(pattern));
            }
        }

        sql.push_str(" ORDER BY timestamp DESC, rowid DESC");

        let limit = filter.limit.unwrap_or(200).min(10_000) as i64;
        let offset = filter.offset.unwrap_or(0) as i64;
        sql.push_str(" LIMIT ? OFFSET ?");
        values.push(rusqlite::types::Value::Integer(limit));
        values.push(rusqlite::types::Value::Integer(offset));

        let mut stmt = guard.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(values), map_history_row)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row??);
        }
        Ok(out)
    }

    pub fn list_batch_entries_desc(
        &self,
        batch_id: &str,
    ) -> Result<Vec<HistoryEntry>, EngineError> {
        let guard = self
            .conn
            .lock()
            .map_err(|_| EngineError::Config("history database lock poisoned".to_owned()))?;
        let mut stmt = guard.prepare(
            "SELECT id, batch_id, folder_id, folder_name, rule_id, rule_name, strategy_label,
                    action_type, source_path, dest_path, file_size, modified_at, timestamp, status
             FROM action_history
             WHERE batch_id = ?1
             ORDER BY timestamp DESC, rowid DESC",
        )?;
        let rows = stmt.query_map(params![batch_id], map_history_row)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row??);
        }
        Ok(out)
    }

    pub fn mark_undone(&self, id: &str) -> Result<(), EngineError> {
        self.mark_batch_undone(&[id.to_owned()])
    }

    pub fn mark_batch_undone(&self, ids: &[String]) -> Result<(), EngineError> {
        if ids.is_empty() {
            return Ok(());
        }
        let mut guard = self
            .conn
            .lock()
            .map_err(|_| EngineError::Config("history database lock poisoned".to_owned()))?;
        let tx = guard.transaction()?;
        {
            let mut stmt =
                tx.prepare("UPDATE action_history SET status = ?1 WHERE id = ?2 AND status = ?3")?;
            for id in ids {
                stmt.execute(params![
                    HistoryStatus::Undone.as_str(),
                    id,
                    HistoryStatus::Applied.as_str()
                ])?;
            }
        }
        tx.commit()?;
        Ok(())
    }
}

fn configure_and_migrate(conn: &mut Connection) -> Result<(), EngineError> {
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA foreign_keys = ON;
         PRAGMA busy_timeout = 5000;",
    )?;

    let version: i32 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version > CURRENT_DB_VERSION {
        return Err(EngineError::UnsupportedSchemaMigration { version });
    }

    if version < 1 {
        let tx = conn.transaction()?;
        tx.execute_batch(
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
            CREATE INDEX IF NOT EXISTS idx_action_history_batch_id ON action_history(batch_id);
            CREATE INDEX IF NOT EXISTS idx_action_history_timestamp ON action_history(timestamp DESC);
            CREATE INDEX IF NOT EXISTS idx_action_history_status ON action_history(status);
            CREATE INDEX IF NOT EXISTS idx_action_history_rule_id ON action_history(rule_id);
            INSERT OR IGNORE INTO schema_migrations (version, applied_at) VALUES (1, strftime('%s', 'now'));
            PRAGMA user_version = 1;",
        )?;
        tx.commit()?;
    }

    if version < 2 {
        let tx = conn.transaction()?;
        tx.execute_batch(
            "ALTER TABLE action_history ADD COLUMN folder_id TEXT NOT NULL DEFAULT '';
             ALTER TABLE action_history ADD COLUMN folder_name TEXT NOT NULL DEFAULT '';
             ALTER TABLE action_history ADD COLUMN strategy_label TEXT NOT NULL DEFAULT '';
             CREATE INDEX IF NOT EXISTS idx_action_history_folder_id ON action_history(folder_id);
             INSERT OR IGNORE INTO schema_migrations (version, applied_at) VALUES (2, strftime('%s', 'now'));
             PRAGMA user_version = 2;",
        )?;
        tx.commit()?;
    }

    Ok(())
}

fn map_history_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Result<HistoryEntry, EngineError>> {
    let id: String = row.get(0)?;
    let batch_id: String = row.get(1)?;
    let folder_id: String = row.get(2)?;
    let folder_name: String = row.get(3)?;
    let rule_id: String = row.get(4)?;
    let rule_name: String = row.get(5)?;
    let strategy_label: String = row.get(6)?;
    let action_raw: String = row.get(7)?;
    let source_path: String = row.get(8)?;
    let dest_path: Option<String> = row.get(9)?;
    let file_size_i64: i64 = row.get(10)?;
    let modified_at: i64 = row.get(11)?;
    let timestamp: i64 = row.get(12)?;
    let status_raw: String = row.get(13)?;

    let parsed = (|| {
        Ok(HistoryEntry {
            id,
            batch_id,
            folder_id,
            folder_name,
            rule_id,
            rule_name,
            strategy_label,
            action_type: parse_action_kind(&action_raw)?,
            source_path,
            dest_path,
            file_size: u64::try_from(file_size_i64).unwrap_or(0),
            modified_at,
            timestamp,
            status: HistoryStatus::parse(&status_raw)?,
        })
    })();

    Ok(parsed)
}
