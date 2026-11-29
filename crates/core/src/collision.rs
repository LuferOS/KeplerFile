use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::error::CoreError;
use crate::safety::validate_file_safety;

const MAX_COLLISION_ATTEMPTS: u32 = 100_000;

pub fn resolve_collision<F>(desired_path: &Path, mut exists: F) -> Result<PathBuf, CoreError>
where
    F: FnMut(&Path) -> bool,
{
    validate_file_safety(desired_path).map_err(|reason| CoreError::UnsafeDestinationPath {
        rule_id: String::new(),
        path: desired_path.to_path_buf(),
        reason,
    })?;

    if !exists(desired_path) {
        return Ok(desired_path.to_path_buf());
    }

    let parent = desired_path
        .parent()
        .ok_or_else(|| CoreError::MissingParentDirectory {
            path: desired_path.to_path_buf(),
        })?;
    let stem = desired_path
        .file_stem()
        .ok_or_else(|| CoreError::MissingFilename {
            path: desired_path.to_path_buf(),
        })?;
    let extension = desired_path.extension();

    for index in 1..=MAX_COLLISION_ATTEMPTS {
        let mut candidate_name = OsString::with_capacity(stem.len() + 16);
        candidate_name.push(stem);
        candidate_name.push(format!(" ({index})"));
        if let Some(ext) = extension {
            if !ext.is_empty() {
                candidate_name.push(".");
                candidate_name.push(ext);
            }
        }
        let candidate_path = parent.join(candidate_name);
        if !exists(&candidate_path) {
            return Ok(candidate_path);
        }
    }

    Err(CoreError::CollisionLimitExceeded {
        path: desired_path.to_path_buf(),
        attempts: MAX_COLLISION_ATTEMPTS,
    })
}
