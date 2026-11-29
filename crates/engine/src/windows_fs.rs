use std::ffi::{OsStr, OsString};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use keplerfile_core::{
    resolve_collision, validate_file_safety, ExclusionEntry, ExclusionMatcher, FileSnapshot,
    NormalizedWindowsPath, WatchedFolder,
};
use uuid::Uuid;

use crate::content::{extract_file_content_preview, ContentExtractOptions};
use crate::echo::EchoSuppressor;
use crate::error::EngineError;

const COPY_BUFFER_BYTES: usize = 64 * 1024;
const MAX_ATOMIC_MOVE_COLLISION_RETRIES: usize = 64;

#[cfg(windows)]
const FILE_ATTRIBUTE_READONLY_FLAG: u32 = 0x0000_0001;
#[cfg(windows)]
const FILE_ATTRIBUTE_HIDDEN_FLAG: u32 = 0x0000_0002;
#[cfg(windows)]
const FILE_ATTRIBUTE_NORMAL_FLAG: u32 = 0x0000_0080;
#[cfg(windows)]
const FILE_ATTRIBUTE_REPARSE_POINT_FLAG: u32 = 0x0000_0400;
#[cfg(windows)]
const ERROR_NOT_SAME_DEVICE_CODE: i32 = 17;
#[cfg(windows)]
const ERROR_SHARING_VIOLATION_CODE: i32 = 32;
#[cfg(windows)]
const ERROR_LOCK_VIOLATION_CODE: i32 = 33;
#[cfg(windows)]
const ERROR_FILE_EXISTS_CODE: i32 = 80;
#[cfg(windows)]
const ERROR_ALREADY_EXISTS_CODE: i32 = 183;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetryPolicy {
    pub max_attempts: u32,
    pub base_delay: Duration,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            max_attempts: 5,
            base_delay: Duration::from_millis(250),
        }
    }
}

impl RetryPolicy {
    pub fn delay_for_attempt(self, attempt: u32) -> Duration {
        let shift = attempt.saturating_sub(1).min(16);
        let factor = 1u32.checked_shl(shift).unwrap_or(u32::MAX);
        self.base_delay.saturating_mul(factor)
    }
}

#[derive(Debug)]
pub enum LockProbeResult {
    Unlocked,
    Locked,
    NotFound,
    IoError(io::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnlockOutcome {
    Unlocked,
    Missing,
    StillLocked { attempts: u32 },
}

pub fn probe_file_unlocked(path: &Path) -> LockProbeResult {
    match open_exclusive_read(path) {
        Ok(_file) => LockProbeResult::Unlocked,
        Err(err) => {
            if is_sharing_violation_error(&err) {
                LockProbeResult::Locked
            } else if err.kind() == io::ErrorKind::NotFound {
                LockProbeResult::NotFound
            } else {
                LockProbeResult::IoError(err)
            }
        }
    }
}

pub async fn wait_until_unlocked(
    path: &Path,
    policy: RetryPolicy,
) -> Result<UnlockOutcome, EngineError> {
    let max_attempts = policy.max_attempts.max(1);
    for attempt in 1..=max_attempts {
        match probe_file_unlocked(path) {
            LockProbeResult::Unlocked => return Ok(UnlockOutcome::Unlocked),
            LockProbeResult::NotFound => return Ok(UnlockOutcome::Missing),
            LockProbeResult::Locked => {
                if attempt == max_attempts {
                    return Ok(UnlockOutcome::StillLocked {
                        attempts: max_attempts,
                    });
                }
                tokio::time::sleep(policy.delay_for_attempt(attempt)).await;
            }
            LockProbeResult::IoError(source) => {
                return Err(EngineError::Io {
                    context: "probing file lock state".to_owned(),
                    path: path.to_path_buf(),
                    source,
                });
            }
        }
    }
    Ok(UnlockOutcome::StillLocked {
        attempts: max_attempts,
    })
}

pub fn snapshot_file(
    path: &Path,
    folder_root: Option<&Path>,
) -> Result<Option<FileSnapshot>, EngineError> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(source) => {
            return Err(EngineError::Io {
                context: "reading file metadata".to_owned(),
                path: path.to_path_buf(),
                source,
            });
        }
    };

    let is_symlink = metadata.file_type().is_symlink();
    let is_reparse_point = is_reparse_point_metadata(&metadata);
    let is_dir = metadata.is_dir();
    let size_bytes = metadata.len();
    let modified_unix_secs = system_time_to_unix_secs(metadata.modified().ok());
    let created_unix_secs = system_time_to_unix_secs(metadata.created().ok());
    let file_name = path
        .file_name()
        .map(OsStr::to_os_string)
        .unwrap_or_default();
    let relative_path =
        folder_root.and_then(|root| path.strip_prefix(root).ok().map(Path::to_path_buf));

    Ok(Some(FileSnapshot {
        path: path.to_path_buf(),
        file_name,
        relative_path,
        size_bytes,
        modified_unix_secs,
        created_unix_secs,
        is_dir,
        is_symlink,
        is_reparse_point,
        content_preview: None,
    }))
}

pub fn snapshot_file_with_content(
    path: &Path,
    folder_root: Option<&Path>,
    extract_options: Option<ContentExtractOptions>,
) -> Result<Option<FileSnapshot>, EngineError> {
    let Some(mut snap) = snapshot_file(path, folder_root)? else {
        return Ok(None);
    };
    if let Some(opts) = extract_options {
        if opts.enabled && !snap.is_dir && !snap.is_symlink && !snap.is_reparse_point {
            snap.content_preview = extract_file_content_preview(path, snap.size_bytes, opts)?;
        }
    }
    Ok(Some(snap))
}

pub fn scan_folder_snapshots(folder: &WatchedFolder) -> Result<Vec<FileSnapshot>, EngineError> {
    scan_folder_snapshots_with_options(
        folder,
        &[],
        ContentExtractOptions {
            enabled: false,
            max_content_scan_mb: 15,
        },
    )
}

pub fn scan_folder_snapshots_with_options(
    folder: &WatchedFolder,
    global_exclusions: &[ExclusionEntry],
    extract_options: ContentExtractOptions,
) -> Result<Vec<FileSnapshot>, EngineError> {
    let exclusion_matcher = ExclusionMatcher::compile(folder, global_exclusions)?;
    let mut snapshots = Vec::new();
    let mut pending_dirs = vec![folder.path.clone()];

    while let Some(dir) = pending_dirs.pop() {
        let entries = match fs::read_dir(&dir) {
            Ok(rd) => rd,
            Err(err) if err.kind() == io::ErrorKind::NotFound => continue,
            Err(source) => {
                return Err(EngineError::Io {
                    context: "reading watched directory".to_owned(),
                    path: dir,
                    source,
                });
            }
        };

        for entry_result in entries {
            let entry = entry_result.map_err(|source| EngineError::Io {
                context: "iterating watched directory".to_owned(),
                path: dir.clone(),
                source,
            })?;
            let entry_path = entry.path();
            let Some(mut snap) = snapshot_file(&entry_path, Some(&folder.path))? else {
                continue;
            };

            if snap.is_dir {
                if exclusion_matcher.matches_directory(&entry_path, snap.relative_path.as_deref()) {
                    snapshots.push(snap);
                    continue;
                }
                if folder.recursive && !snap.is_symlink && !snap.is_reparse_point {
                    pending_dirs.push(entry_path);
                }
                continue;
            }

            if !snap.is_symlink
                && !snap.is_reparse_point
                && extract_options.enabled
                && !exclusion_matcher.matches_file(&snap.path, snap.relative_path.as_deref())
            {
                snap.content_preview =
                    extract_file_content_preview(&snap.path, snap.size_bytes, extract_options)?;
            }

            snapshots.push(snap);
        }
    }

    Ok(snapshots)
}

pub fn move_file_with_fallback(
    source: &Path,
    desired_dest: &Path,
    echo: Option<&EchoSuppressor>,
) -> Result<(PathBuf, u64), EngineError> {
    let meta = fs::symlink_metadata(source).map_err(|source_err| EngineError::Io {
        context: "reading source metadata before move".to_owned(),
        path: source.to_path_buf(),
        source: source_err,
    })?;
    let expected_size = meta.len();

    let dest_parent = desired_dest.parent().ok_or_else(|| {
        keplerfile_core::CoreError::MissingParentDirectory {
            path: desired_dest.to_path_buf(),
        }
    })?;
    fs::create_dir_all(dest_parent).map_err(|err| EngineError::Io {
        context: "creating destination parent directory".to_owned(),
        path: dest_parent.to_path_buf(),
        source: err,
    })?;

    let case_only_same_file = is_case_only_same_path(source, desired_dest);
    if case_only_same_file {
        if let Some(suppressor) = echo {
            suppressor.record(source);
            suppressor.record(desired_dest);
        }
        match move_no_overwrite(source, desired_dest) {
            Ok(()) => return Ok((desired_dest.to_path_buf(), expected_size)),
            Err(err) if is_cross_device_error(&err) => {
                return move_via_staged_copy_exact(source, desired_dest, true, echo);
            }
            Err(err) => {
                return Err(EngineError::Io {
                    context: "renaming file case".to_owned(),
                    path: desired_dest.to_path_buf(),
                    source: err,
                });
            }
        }
    }

    for _ in 0..MAX_ATOMIC_MOVE_COLLISION_RETRIES {
        let candidate_dest = resolve_collision(desired_dest, |p| p.exists())?;
        validate_file_safety(&candidate_dest)?;

        if let Some(suppressor) = echo {
            suppressor.record(source);
            suppressor.record(&candidate_dest);
        }

        match move_no_overwrite(source, &candidate_dest) {
            Ok(()) => return Ok((candidate_dest, expected_size)),
            Err(err) if is_already_exists_error(&err) => continue,
            Err(err) if is_cross_device_error(&err) => {
                return move_via_staged_copy_with_collision(source, desired_dest, echo);
            }
            Err(err) => {
                return Err(EngineError::Io {
                    context: "moving file".to_owned(),
                    path: candidate_dest,
                    source: err,
                });
            }
        }
    }

    Err(EngineError::Core(
        keplerfile_core::CoreError::CollisionLimitExceeded {
            path: desired_dest.to_path_buf(),
            attempts: MAX_ATOMIC_MOVE_COLLISION_RETRIES as u32,
        },
    ))
}

pub fn move_file_exact_no_collision(
    source: &Path,
    exact_dest: &Path,
    echo: Option<&EchoSuppressor>,
) -> Result<u64, EngineError> {
    let meta = fs::symlink_metadata(source).map_err(|source_err| EngineError::Io {
        context: "reading source metadata for exact move".to_owned(),
        path: source.to_path_buf(),
        source: source_err,
    })?;
    let expected_size = meta.len();
    let case_only_same_file = is_case_only_same_path(source, exact_dest);

    if !case_only_same_file && exact_dest.exists() {
        return Err(EngineError::UndoSourceCollision {
            source_path: exact_dest.to_path_buf(),
        });
    }

    let dest_parent =
        exact_dest
            .parent()
            .ok_or_else(|| keplerfile_core::CoreError::MissingParentDirectory {
                path: exact_dest.to_path_buf(),
            })?;
    fs::create_dir_all(dest_parent).map_err(|err| EngineError::Io {
        context: "creating parent directory for undo".to_owned(),
        path: dest_parent.to_path_buf(),
        source: err,
    })?;

    if let Some(suppressor) = echo {
        suppressor.record(source);
        suppressor.record(exact_dest);
    }

    match move_no_overwrite(source, exact_dest) {
        Ok(()) => Ok(expected_size),
        Err(err) if is_already_exists_error(&err) && !case_only_same_file => {
            Err(EngineError::UndoSourceCollision {
                source_path: exact_dest.to_path_buf(),
            })
        }
        Err(err) if is_cross_device_error(&err) => {
            let (_, size) =
                move_via_staged_copy_exact(source, exact_dest, case_only_same_file, echo)?;
            Ok(size)
        }
        Err(err) => Err(EngineError::Io {
            context: "restoring file during undo".to_owned(),
            path: exact_dest.to_path_buf(),
            source: err,
        }),
    }
}

pub fn copy_file_safely(
    source: &Path,
    desired_dest: &Path,
    echo: Option<&EchoSuppressor>,
) -> Result<(PathBuf, u64), EngineError> {
    let (staged_temp, expected_size, source_attrs) =
        write_verified_hidden_temp(source, desired_dest, echo)?;

    let promote_result = promote_temp_with_collision(&staged_temp, desired_dest, echo);
    match promote_result {
        Ok(final_dest) => {
            restore_non_hidden_attributes(&final_dest, source_attrs);
            Ok((final_dest, expected_size))
        }
        Err(err) => {
            cleanup_internal_temp_file(&staged_temp);
            Err(err)
        }
    }
}

pub fn move_via_staged_copy_with_collision(
    source: &Path,
    desired_dest: &Path,
    echo: Option<&EchoSuppressor>,
) -> Result<(PathBuf, u64), EngineError> {
    let (staged_temp, expected_size, source_attrs) =
        write_verified_hidden_temp(source, desired_dest, echo)?;

    let promote_result = promote_temp_with_collision(&staged_temp, desired_dest, echo);
    let final_dest = match promote_result {
        Ok(path) => path,
        Err(err) => {
            cleanup_internal_temp_file(&staged_temp);
            return Err(err);
        }
    };

    restore_non_hidden_attributes(&final_dest, source_attrs);

    let verified_dest_size = fs::symlink_metadata(&final_dest)
        .map_err(|err| EngineError::Io {
            context: "verifying promoted destination file".to_owned(),
            path: final_dest.clone(),
            source: err,
        })?
        .len();
    if verified_dest_size != expected_size {
        return Err(EngineError::CrossVolumeSizeVerificationFailed {
            temp_path: final_dest,
            expected: expected_size,
            actual: verified_dest_size,
        });
    }

    remove_transferred_source(source, echo)?;
    Ok((final_dest, expected_size))
}

fn move_via_staged_copy_exact(
    source: &Path,
    exact_dest: &Path,
    allow_case_only_same_path: bool,
    echo: Option<&EchoSuppressor>,
) -> Result<(PathBuf, u64), EngineError> {
    let (staged_temp, expected_size, source_attrs) =
        write_verified_hidden_temp(source, exact_dest, echo)?;

    if !allow_case_only_same_path && exact_dest.exists() {
        cleanup_internal_temp_file(&staged_temp);
        return Err(EngineError::UndoSourceCollision {
            source_path: exact_dest.to_path_buf(),
        });
    }

    if let Some(suppressor) = echo {
        suppressor.record(exact_dest);
    }

    if let Err(err) = move_no_overwrite(&staged_temp, exact_dest) {
        cleanup_internal_temp_file(&staged_temp);
        if is_already_exists_error(&err) && !allow_case_only_same_path {
            return Err(EngineError::UndoSourceCollision {
                source_path: exact_dest.to_path_buf(),
            });
        }
        return Err(EngineError::Io {
            context: "promoting staged cross-volume file to exact destination".to_owned(),
            path: exact_dest.to_path_buf(),
            source: err,
        });
    }

    restore_non_hidden_attributes(exact_dest, source_attrs);

    let verified_dest_size = fs::symlink_metadata(exact_dest)
        .map_err(|err| EngineError::Io {
            context: "verifying promoted destination file".to_owned(),
            path: exact_dest.to_path_buf(),
            source: err,
        })?
        .len();
    if verified_dest_size != expected_size {
        return Err(EngineError::CrossVolumeSizeVerificationFailed {
            temp_path: exact_dest.to_path_buf(),
            expected: expected_size,
            actual: verified_dest_size,
        });
    }

    remove_transferred_source(source, echo)?;
    Ok((exact_dest.to_path_buf(), expected_size))
}

fn write_verified_hidden_temp(
    source: &Path,
    desired_dest: &Path,
    echo: Option<&EchoSuppressor>,
) -> Result<(PathBuf, u64, u32), EngineError> {
    let dest_parent = desired_dest.parent().ok_or_else(|| {
        keplerfile_core::CoreError::MissingParentDirectory {
            path: desired_dest.to_path_buf(),
        }
    })?;
    fs::create_dir_all(dest_parent).map_err(|err| EngineError::Io {
        context: "creating destination parent directory".to_owned(),
        path: dest_parent.to_path_buf(),
        source: err,
    })?;

    let mut src_file = open_exclusive_read(source).map_err(|err| EngineError::Io {
        context: "opening source file with exclusive read share mode".to_owned(),
        path: source.to_path_buf(),
        source: err,
    })?;

    let src_meta = src_file.metadata().map_err(|err| EngineError::Io {
        context: "reading opened source metadata".to_owned(),
        path: source.to_path_buf(),
        source: err,
    })?;
    let expected_size = src_meta.len();
    let source_attrs = raw_windows_attributes(&src_meta);

    let temp_name = format!(".keplerfile.{}.tmp", Uuid::new_v4().simple());
    let temp_path = dest_parent.join(temp_name);

    if let Some(suppressor) = echo {
        suppressor.record(&temp_path);
    }

    let mut tmp_file = create_hidden_temp_file(&temp_path).map_err(|err| EngineError::Io {
        context: "creating hidden staged temporary file".to_owned(),
        path: temp_path.clone(),
        source: err,
    })?;

    let copy_result = copy_buffered(&mut src_file, &mut tmp_file);
    let copied_bytes = match copy_result {
        Ok(bytes) => bytes,
        Err(err) => {
            drop(tmp_file);
            cleanup_internal_temp_file(&temp_path);
            return Err(EngineError::Io {
                context: "copying bytes into staged temporary file".to_owned(),
                path: temp_path,
                source: err,
            });
        }
    };

    if let Err(err) = tmp_file.flush().and_then(|()| tmp_file.sync_all()) {
        drop(tmp_file);
        cleanup_internal_temp_file(&temp_path);
        return Err(EngineError::Io {
            context: "flushing staged temporary file to disk".to_owned(),
            path: temp_path,
            source: err,
        });
    }
    drop(tmp_file);
    drop(src_file);

    let disk_size = match fs::symlink_metadata(&temp_path) {
        Ok(meta) => meta.len(),
        Err(err) => {
            cleanup_internal_temp_file(&temp_path);
            return Err(EngineError::Io {
                context: "verifying staged temporary file metadata".to_owned(),
                path: temp_path,
                source: err,
            });
        }
    };

    if copied_bytes != expected_size || disk_size != expected_size {
        cleanup_internal_temp_file(&temp_path);
        return Err(EngineError::CrossVolumeSizeVerificationFailed {
            temp_path,
            expected: expected_size,
            actual: disk_size,
        });
    }

    Ok((temp_path, expected_size, source_attrs))
}

fn promote_temp_with_collision(
    staged_temp: &Path,
    desired_dest: &Path,
    echo: Option<&EchoSuppressor>,
) -> Result<PathBuf, EngineError> {
    clear_hidden_attribute(staged_temp);

    for _ in 0..MAX_ATOMIC_MOVE_COLLISION_RETRIES {
        let candidate_dest = resolve_collision(desired_dest, |p| p.exists())?;
        validate_file_safety(&candidate_dest)?;

        if let Some(suppressor) = echo {
            suppressor.record(&candidate_dest);
        }

        match move_no_overwrite(staged_temp, &candidate_dest) {
            Ok(()) => return Ok(candidate_dest),
            Err(err) if is_already_exists_error(&err) => continue,
            Err(err) => {
                return Err(EngineError::Io {
                    context: "promoting staged temporary file to destination".to_owned(),
                    path: candidate_dest,
                    source: err,
                });
            }
        }
    }

    Err(EngineError::Core(
        keplerfile_core::CoreError::CollisionLimitExceeded {
            path: desired_dest.to_path_buf(),
            attempts: MAX_ATOMIC_MOVE_COLLISION_RETRIES as u32,
        },
    ))
}

fn copy_buffered(reader: &mut File, writer: &mut File) -> io::Result<u64> {
    let mut buf = vec![0u8; COPY_BUFFER_BYTES];
    let mut total = 0u64;
    loop {
        let read_bytes = reader.read(&mut buf)?;
        if read_bytes == 0 {
            break;
        }
        writer.write_all(&buf[..read_bytes])?;
        total = total.saturating_add(read_bytes as u64);
    }
    Ok(total)
}

fn open_exclusive_read(path: &Path) -> io::Result<File> {
    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        opts.share_mode(0);
    }
    opts.open(path)
}

fn create_hidden_temp_file(path: &Path) -> io::Result<File> {
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        opts.attributes(FILE_ATTRIBUTE_HIDDEN_FLAG);
    }
    opts.open(path)
}

pub(crate) fn cleanup_internal_temp_file(temp_path: &Path) {
    let _ = fs::remove_file(temp_path);
}

fn remove_transferred_source(
    source: &Path,
    echo: Option<&EchoSuppressor>,
) -> Result<(), EngineError> {
    if let Some(suppressor) = echo {
        suppressor.record(source);
    }
    clear_readonly_attribute(source);
    fs::remove_file(source).map_err(|err| EngineError::Io {
        context: "removing source file after verified cross-volume transfer".to_owned(),
        path: source.to_path_buf(),
        source: err,
    })
}

fn clear_readonly_attribute(path: &Path) {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::SetFileAttributesW;

        if let Ok(meta) = fs::symlink_metadata(path) {
            let attrs = raw_windows_attributes(&meta);
            if (attrs & FILE_ATTRIBUTE_READONLY_FLAG) != 0 {
                let updated = attrs & !FILE_ATTRIBUTE_READONLY_FLAG;
                let final_attrs = if updated == 0 {
                    FILE_ATTRIBUTE_NORMAL_FLAG
                } else {
                    updated
                };
                let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
                wide.push(0);
                unsafe {
                    let _ = SetFileAttributesW(wide.as_ptr(), final_attrs);
                }
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = path;
    }
}

fn is_case_only_same_path(a: &Path, b: &Path) -> bool {
    if a.as_os_str() == b.as_os_str() {
        return false;
    }
    matches!(
        (NormalizedWindowsPath::parse(a), NormalizedWindowsPath::parse(b)),
        (Ok(na), Ok(nb)) if na == nb
    )
}

fn move_no_overwrite(source: &Path, dest: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::MoveFileExW;

        let mut src_wide: Vec<u16> = source.as_os_str().encode_wide().collect();
        src_wide.push(0);
        let mut dst_wide: Vec<u16> = dest.as_os_str().encode_wide().collect();
        dst_wide.push(0);

        let ok = unsafe { MoveFileExW(src_wide.as_ptr(), dst_wide.as_ptr(), 0) };
        if ok == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }
    #[cfg(not(windows))]
    {
        if dest.exists() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "destination already exists",
            ));
        }
        fs::rename(source, dest)
    }
}

fn clear_hidden_attribute(path: &Path) {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::SetFileAttributesW;

        let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
        wide.push(0);
        unsafe {
            let _ = SetFileAttributesW(wide.as_ptr(), FILE_ATTRIBUTE_NORMAL_FLAG);
        }
    }
    #[cfg(not(windows))]
    {
        let _ = path;
    }
}

fn restore_non_hidden_attributes(path: &Path, source_attrs: u32) {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::SetFileAttributesW;

        let sanitized = source_attrs & !FILE_ATTRIBUTE_HIDDEN_FLAG;
        let final_attrs = if sanitized == 0 {
            FILE_ATTRIBUTE_NORMAL_FLAG
        } else {
            sanitized
        };
        let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
        wide.push(0);
        unsafe {
            let _ = SetFileAttributesW(wide.as_ptr(), final_attrs);
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (path, source_attrs);
    }
}

fn raw_windows_attributes(meta: &fs::Metadata) -> u32 {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes()
    }
    #[cfg(not(windows))]
    {
        let _ = meta;
        0
    }
}

fn is_reparse_point_metadata(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT_FLAG) != 0
    }
    #[cfg(not(windows))]
    {
        let _ = meta;
        false
    }
}

fn is_sharing_violation_error(err: &io::Error) -> bool {
    #[cfg(windows)]
    {
        matches!(
            err.raw_os_error(),
            Some(ERROR_SHARING_VIOLATION_CODE) | Some(ERROR_LOCK_VIOLATION_CODE)
        )
    }
    #[cfg(not(windows))]
    {
        let _ = err;
        false
    }
}

fn is_cross_device_error(err: &io::Error) -> bool {
    if err.kind() == io::ErrorKind::CrossesDevices {
        return true;
    }
    #[cfg(windows)]
    {
        err.raw_os_error() == Some(ERROR_NOT_SAME_DEVICE_CODE)
    }
    #[cfg(not(windows))]
    {
        false
    }
}

fn is_already_exists_error(err: &io::Error) -> bool {
    if err.kind() == io::ErrorKind::AlreadyExists {
        return true;
    }
    #[cfg(windows)]
    {
        matches!(
            err.raw_os_error(),
            Some(ERROR_FILE_EXISTS_CODE) | Some(ERROR_ALREADY_EXISTS_CODE)
        )
    }
    #[cfg(not(windows))]
    {
        false
    }
}

pub fn system_time_to_unix_secs(time: Option<SystemTime>) -> i64 {
    let Some(t) = time else {
        return 0;
    };
    match t.duration_since(UNIX_EPOCH) {
        Ok(d) => i64::try_from(d.as_secs()).unwrap_or(i64::MAX),
        Err(err) => {
            let secs = i64::try_from(err.duration().as_secs()).unwrap_or(i64::MAX);
            secs.saturating_neg()
        }
    }
}

pub fn current_unix_secs() -> i64 {
    system_time_to_unix_secs(Some(SystemTime::now()))
}

pub fn to_os_string_lossy_path(raw: &str) -> PathBuf {
    PathBuf::from(OsString::from(raw))
}
