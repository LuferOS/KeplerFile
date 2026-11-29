use std::fs;
use std::path::{Path, PathBuf};

use keplerfile_core::{export_rules_json, import_rules_json, RulesConfig};
use uuid::Uuid;

use crate::error::EngineError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppDataPaths {
    pub data_dir: PathBuf,
    pub rules_path: PathBuf,
    pub history_db_path: PathBuf,
}

impl AppDataPaths {
    pub fn resolve_default() -> Result<Self, EngineError> {
        let base = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("USERPROFILE")
                    .map(|p| PathBuf::from(p).join("AppData").join("Roaming"))
            })
            .ok_or_else(|| {
                EngineError::Config("could not resolve APPDATA directory for KeplerFile".to_owned())
            })?;
        Ok(Self::from_data_dir(base.join("KeplerFile")))
    }

    pub fn from_data_dir(data_dir: PathBuf) -> Self {
        let rules_path = data_dir.join("rules.json");
        let history_db_path = data_dir.join("history.db");
        Self {
            data_dir,
            rules_path,
            history_db_path,
        }
    }
}

pub fn load_or_init_rules_config(path: &Path) -> Result<RulesConfig, EngineError> {
    if !path.exists() {
        let default_cfg = RulesConfig::default();
        save_rules_config(path, &default_cfg)?;
        return Ok(default_cfg);
    }
    let raw = fs::read_to_string(path).map_err(|source| EngineError::Io {
        context: "reading rules.json".to_owned(),
        path: path.to_path_buf(),
        source,
    })?;
    Ok(import_rules_json(&raw)?)
}

pub fn save_rules_config(path: &Path, config: &RulesConfig) -> Result<(), EngineError> {
    let serialized = export_rules_json(config)?;
    let parent = path.parent().ok_or_else(|| {
        EngineError::Config(format!(
            "rules config path '{}' has no parent directory",
            path.display()
        ))
    })?;
    fs::create_dir_all(parent).map_err(|source| EngineError::Io {
        context: "creating KeplerFile config directory".to_owned(),
        path: parent.to_path_buf(),
        source,
    })?;

    let temp_path = parent.join(format!(".rules.{}.tmp", Uuid::new_v4().simple()));
    fs::write(&temp_path, serialized.as_bytes()).map_err(|source| EngineError::Io {
        context: "writing temporary rules.json".to_owned(),
        path: temp_path.clone(),
        source,
    })?;

    if let Err(source) = fs::rename(&temp_path, path) {
        crate::windows_fs::cleanup_internal_temp_file(&temp_path);
        return Err(EngineError::Io {
            context: "replacing rules.json".to_owned(),
            path: path.to_path_buf(),
            source,
        });
    }

    Ok(())
}
