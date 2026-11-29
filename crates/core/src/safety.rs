use std::ffi::OsStr;
use std::path::{Component, Path, Prefix};

use crate::error::PathSafetyViolation;

pub const IGNORED_TEMP_EXTENSIONS: [&str; 5] =
    ["crdownload", "part", "tmp", "opdownload", "download"];

const RESERVED_WINDOWS_NAMES: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

const INVALID_WINDOWS_FILENAME_CHARS: [char; 9] = ['<', '>', ':', '"', '/', '\\', '|', '?', '*'];

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum NormalizedPrefix {
    Disk(u8),
    Unc(Vec<u16>, Vec<u16>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct NormalizedWindowsPath {
    prefix: NormalizedPrefix,
    segments: Vec<Vec<u16>>,
}

impl NormalizedWindowsPath {
    pub fn parse(path: &Path) -> Result<Self, PathSafetyViolation> {
        if path.as_os_str().is_empty() {
            return Err(PathSafetyViolation::Empty);
        }

        let mut prefix_out: Option<NormalizedPrefix> = None;
        let mut saw_root = false;
        let mut segments: Vec<Vec<u16>> = Vec::new();

        for component in path.components() {
            match component {
                Component::Prefix(prefix_component) => {
                    let parsed = match prefix_component.kind() {
                        Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => {
                            NormalizedPrefix::Disk(letter.to_ascii_uppercase())
                        }
                        Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => {
                            NormalizedPrefix::Unc(
                                normalize_segment_key(server),
                                normalize_segment_key(share),
                            )
                        }
                        Prefix::DeviceNS(_) | Prefix::Verbatim(_) => {
                            return Err(PathSafetyViolation::UnsupportedPrefix);
                        }
                    };
                    prefix_out = Some(parsed);
                }
                Component::RootDir => {
                    if prefix_out.is_none() {
                        return Err(PathSafetyViolation::NotAbsolute);
                    }
                    saw_root = true;
                }
                Component::CurDir => {}
                Component::ParentDir => {
                    if segments.pop().is_none() {
                        return Err(PathSafetyViolation::TraversalAboveRoot);
                    }
                }
                Component::Normal(segment) => {
                    if !saw_root {
                        return Err(PathSafetyViolation::NotAbsolute);
                    }
                    let key = normalize_segment_key(segment);
                    if !key.is_empty() {
                        segments.push(key);
                    }
                }
            }
        }

        let Some(prefix) = prefix_out else {
            return Err(PathSafetyViolation::NotAbsolute);
        };
        if !saw_root {
            return Err(PathSafetyViolation::NotAbsolute);
        }

        Ok(Self { prefix, segments })
    }

    pub fn segments(&self) -> &[Vec<u16>] {
        &self.segments
    }

    pub fn is_root(&self) -> bool {
        self.segments.is_empty()
    }

    pub fn is_descendant_of(&self, ancestor: &Self) -> bool {
        if self.prefix != ancestor.prefix {
            return false;
        }
        if self.segments.len() <= ancestor.segments.len() {
            return false;
        }
        self.segments[..ancestor.segments.len()] == ancestor.segments[..]
    }

    pub fn is_same_or_descendant_of(&self, ancestor: &Self) -> bool {
        self == ancestor || self.is_descendant_of(ancestor)
    }

    pub fn check_protected_location(&self) -> Result<(), PathSafetyViolation> {
        if self.segments.is_empty() {
            return Err(PathSafetyViolation::DriveRoot);
        }

        let windows_key = ascii_lower_utf16("windows");
        let program_files_key = ascii_lower_utf16("program files");
        let program_files_x86_key = ascii_lower_utf16("program files (x86)");
        let program_data_key = ascii_lower_utf16("programdata");
        let recycle_bin_key = ascii_lower_utf16("$recycle.bin");
        let app_data_key = ascii_lower_utf16("appdata");

        let first = &self.segments[0];
        if *first == windows_key {
            return Err(PathSafetyViolation::WindowsDirectory);
        }
        if *first == program_files_key {
            return Err(PathSafetyViolation::ProgramFiles);
        }
        if *first == program_files_x86_key {
            return Err(PathSafetyViolation::ProgramFilesX86);
        }
        if *first == program_data_key {
            return Err(PathSafetyViolation::ProgramData);
        }

        for segment in &self.segments {
            if *segment == recycle_bin_key {
                return Err(PathSafetyViolation::RecycleBin);
            }
            if *segment == app_data_key {
                return Err(PathSafetyViolation::AppData);
            }
        }

        Ok(())
    }
}

pub fn validate_directory_safety(
    path: &Path,
) -> Result<NormalizedWindowsPath, PathSafetyViolation> {
    let normalized = NormalizedWindowsPath::parse(path)?;
    normalized.check_protected_location()?;
    Ok(normalized)
}

pub fn validate_file_safety(path: &Path) -> Result<NormalizedWindowsPath, PathSafetyViolation> {
    let normalized = NormalizedWindowsPath::parse(path)?;
    normalized.check_protected_location()?;
    if normalized.segments().len() <= 1 {
        return Err(PathSafetyViolation::FileInDriveRoot);
    }
    if let Some(name) = path.file_name() {
        validate_windows_filename_os(name)?;
    }
    Ok(normalized)
}

pub fn validate_windows_filename_os(name: &OsStr) -> Result<(), PathSafetyViolation> {
    if name.is_empty() {
        return Err(PathSafetyViolation::InvalidWindowsFilename {
            name: String::new(),
        });
    }

    if let Some(utf8) = name.to_str() {
        return validate_windows_filename_str(utf8);
    }

    let wide = os_str_to_wide(name);
    if wide.is_empty() {
        return Err(PathSafetyViolation::InvalidWindowsFilename {
            name: String::new(),
        });
    }
    let last_code = wide[wide.len() - 1];
    if last_code == u16::from(b'.') || last_code == u16::from(b' ') {
        return Err(PathSafetyViolation::InvalidWindowsFilename {
            name: name.to_string_lossy().into_owned(),
        });
    }
    for &unit in &wide {
        if unit < 32 {
            return Err(PathSafetyViolation::InvalidWindowsFilename {
                name: name.to_string_lossy().into_owned(),
            });
        }
        for bad in INVALID_WINDOWS_FILENAME_CHARS {
            if unit == u16::from(bad as u8) {
                return Err(PathSafetyViolation::InvalidWindowsFilename {
                    name: name.to_string_lossy().into_owned(),
                });
            }
        }
    }

    Ok(())
}

pub fn validate_windows_filename_str(name: &str) -> Result<(), PathSafetyViolation> {
    if name.is_empty() || name == "." || name == ".." {
        return Err(PathSafetyViolation::InvalidWindowsFilename {
            name: name.to_owned(),
        });
    }
    if name.ends_with(' ') || name.ends_with('.') {
        return Err(PathSafetyViolation::InvalidWindowsFilename {
            name: name.to_owned(),
        });
    }
    if name
        .chars()
        .any(|c| (c as u32) < 32 || INVALID_WINDOWS_FILENAME_CHARS.contains(&c))
    {
        return Err(PathSafetyViolation::InvalidWindowsFilename {
            name: name.to_owned(),
        });
    }

    let base = name.split('.').next().unwrap_or(name);
    if RESERVED_WINDOWS_NAMES
        .iter()
        .any(|reserved| base.eq_ignore_ascii_case(reserved))
    {
        return Err(PathSafetyViolation::ReservedWindowsName {
            name: name.to_owned(),
        });
    }

    Ok(())
}

pub fn is_ignored_temp_extension(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(OsStr::to_str) else {
        return false;
    };
    IGNORED_TEMP_EXTENSIONS
        .iter()
        .any(|ignored| ext.eq_ignore_ascii_case(ignored))
}

pub fn os_str_to_wide(value: &OsStr) -> Vec<u16> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        value.encode_wide().collect()
    }
    #[cfg(not(windows))]
    {
        value.to_string_lossy().encode_utf16().collect()
    }
}

pub fn normalize_segment_key(segment: &OsStr) -> Vec<u16> {
    let mut wide = os_str_to_wide(segment);
    while let Some(&last) = wide.last() {
        if last == u16::from(b' ') || last == u16::from(b'.') {
            wide.pop();
        } else {
            break;
        }
    }
    lowercase_wide(&wide)
}

fn ascii_lower_utf16(text: &str) -> Vec<u16> {
    text.chars()
        .flat_map(|c| c.to_lowercase())
        .flat_map(|c| {
            let mut buf = [0u16; 2];
            c.encode_utf16(&mut buf).to_vec()
        })
        .collect()
}

fn lowercase_wide(wide: &[u16]) -> Vec<u16> {
    let mut out = Vec::with_capacity(wide.len());
    for decoded in char::decode_utf16(wide.iter().copied()) {
        match decoded {
            Ok(ch) => {
                for lower in ch.to_lowercase() {
                    let mut buf = [0u16; 2];
                    out.extend_from_slice(lower.encode_utf16(&mut buf));
                }
            }
            Err(unpaired) => {
                out.push(unpaired.unpaired_surrogate());
            }
        }
    }
    out
}
