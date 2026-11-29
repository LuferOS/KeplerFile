use std::ffi::{OsStr, OsString};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::safety::validate_windows_filename_str;
use crate::smart::sanitize_folder_segment;

const MAX_AI_SUBFOLDER_DEPTH: usize = 5;
const MAX_AI_REASON_CHARS: usize = 80;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiAnalystSummary {
    pub source_path: PathBuf,
    pub topic: String,
    pub summary: String,
    pub category: String,
    #[serde(default)]
    pub suggested_filename: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiProposalItem {
    pub source_path: PathBuf,
    pub target_subfolder: String,
    #[serde(default)]
    pub suggested_filename: Option<String>,
    pub reason: String,
}

pub fn sanitize_ai_relative_subpath(raw_subfolder: &str) -> Result<PathBuf, String> {
    let trimmed = raw_subfolder.trim();
    if trimmed.is_empty() {
        return Err("AI returned an empty target_subfolder".to_owned());
    }
    if trimmed.chars().any(|c| (c as u32) < 32) {
        return Err("AI target_subfolder contains control characters".to_owned());
    }
    if trimmed.starts_with('/') || trimmed.starts_with('\\') {
        return Err("AI target_subfolder cannot be an absolute or rooted path".to_owned());
    }
    if trimmed.contains(':') {
        return Err("AI target_subfolder cannot contain a drive prefix or colon".to_owned());
    }

    let raw_segments: Vec<&str> = trimmed.split(['/', '\\']).collect();
    let mut safe_path = PathBuf::new();
    let mut depth = 0usize;

    for raw_seg in raw_segments {
        let seg = raw_seg.trim();
        if seg.is_empty() {
            continue;
        }
        if seg == "." || seg == ".." || seg.contains("..") {
            return Err("AI target_subfolder attempted directory traversal".to_owned());
        }
        let cleaned = sanitize_folder_segment(seg, "Carpeta");
        if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
            return Err("AI target_subfolder resolved to an invalid folder segment".to_owned());
        }
        depth += 1;
        if depth > MAX_AI_SUBFOLDER_DEPTH {
            return Err("AI target_subfolder exceeded maximum nested depth".to_owned());
        }
        safe_path.push(cleaned);
    }

    if safe_path.as_os_str().is_empty() {
        return Err("AI target_subfolder had no valid folder segments".to_owned());
    }

    Ok(safe_path)
}

pub fn sanitize_ai_filename(
    raw_suggested: Option<&str>,
    fallback_name: &OsStr,
) -> Result<OsString, String> {
    let Some(suggested) = raw_suggested else {
        return Ok(fallback_name.to_os_string());
    };
    let trimmed = suggested.trim();
    if trimmed.is_empty() {
        return Ok(fallback_name.to_os_string());
    }
    if trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
        || trimmed.contains(':')
    {
        return Err("AI suggested_filename contains path separators or traversal".to_owned());
    }

    let cleaned = trimmed.trim_end_matches(['.', ' ']);
    if cleaned.is_empty() {
        return Err("AI suggested_filename is empty after sanitization".to_owned());
    }

    let fallback_path = std::path::Path::new(fallback_name);
    let orig_ext = fallback_path.extension().and_then(OsStr::to_str);
    let suggested_path = std::path::Path::new(cleaned);
    let suggested_ext = suggested_path.extension().and_then(OsStr::to_str);

    if let Some(s_ext) = suggested_ext {
        let same_as_original = orig_ext.is_some_and(|o_ext| o_ext.eq_ignore_ascii_case(s_ext));
        if !same_as_original && is_dangerous_executable_ext(s_ext) {
            return Err("AI suggested_filename attempted executable extension spoofing".to_owned());
        }
    }

    let final_name = match orig_ext {
        Some(ext) if !ext.is_empty() => {
            let same_ext = suggested_ext.is_some_and(|s_ext| s_ext.eq_ignore_ascii_case(ext));
            if same_ext {
                cleaned.to_owned()
            } else {
                let stem = suggested_path
                    .file_stem()
                    .and_then(OsStr::to_str)
                    .unwrap_or(cleaned)
                    .trim_end_matches(['.', ' ']);
                if stem.is_empty() {
                    return Err("AI suggested_filename stem is empty".to_owned());
                }
                format!("{stem}.{ext}")
            }
        }
        _ => cleaned.to_owned(),
    };

    validate_windows_filename_str(&final_name).map_err(|err| err.to_string())?;
    Ok(OsString::from(final_name))
}

fn is_dangerous_executable_ext(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "exe"
            | "bat"
            | "cmd"
            | "com"
            | "cpl"
            | "hta"
            | "js"
            | "jse"
            | "lnk"
            | "msi"
            | "msp"
            | "pif"
            | "ps1"
            | "reg"
            | "scr"
            | "vb"
            | "vbe"
            | "vbs"
            | "wsf"
            | "wsh"
    )
}

pub fn format_ai_reason_label(raw_reason: &str) -> String {
    let normalized = raw_reason.split_whitespace().collect::<Vec<_>>().join(" ");
    let clipped: String = normalized.chars().take(MAX_AI_REASON_CHARS).collect();
    if clipped.is_empty() {
        "IA: Clasificación inteligente".to_owned()
    } else if clipped.starts_with("IA:") {
        clipped
    } else {
        format!("IA: {clipped}")
    }
}
