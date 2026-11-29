use std::fs::File;
use std::io::{BufReader, Read};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;

use keplerfile_core::DEFAULT_MAX_CONTENT_SCAN_MB;
use quick_xml::events::Event;
use quick_xml::Reader;

use crate::error::EngineError;

pub const MAX_EXTRACTED_TEXT_BYTES: usize = 65_536;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContentExtractOptions {
    pub enabled: bool,
    pub max_content_scan_mb: u32,
}

impl Default for ContentExtractOptions {
    fn default() -> Self {
        Self {
            enabled: true,
            max_content_scan_mb: DEFAULT_MAX_CONTENT_SCAN_MB,
        }
    }
}

pub fn supports_content_extraction(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "txt" | "md" | "csv" | "json" | "xml" | "log" | "docx" | "pdf"
    )
}

pub fn extract_file_content_preview(
    path: &Path,
    size_bytes: u64,
    options: ContentExtractOptions,
) -> Result<Option<String>, EngineError> {
    if !options.enabled || !supports_content_extraction(path) {
        return Ok(None);
    }

    let max_bytes = u64::from(options.max_content_scan_mb.max(1)).saturating_mul(1_048_576);
    if size_bytes > max_bytes {
        return Ok(None);
    }

    let Some(ext) = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
    else {
        return Ok(None);
    };

    let extracted = match ext.as_str() {
        "txt" | "md" | "csv" | "json" | "xml" | "log" => extract_plain_text(path, max_bytes),
        "docx" => extract_docx_text(path, max_bytes),
        "pdf" => extract_pdf_text(path, max_bytes),
        _ => None,
    };

    Ok(extracted.and_then(finalize_extracted_text))
}

fn extract_plain_text(path: &Path, max_bytes: u64) -> Option<String> {
    let file = File::open(path).ok()?;
    let read_cap = (MAX_EXTRACTED_TEXT_BYTES as u64 + 64).min(max_bytes);
    let mut buffer = Vec::with_capacity(read_cap as usize);
    file.take(read_cap).read_to_end(&mut buffer).ok()?;
    let text = String::from_utf8_lossy(&buffer).into_owned();
    Some(text)
}

fn extract_docx_text(path: &Path, max_bytes: u64) -> Option<String> {
    let file = File::open(path).ok()?;
    let actual_size = file.metadata().ok().map(|m| m.len()).unwrap_or(0);
    if actual_size > max_bytes {
        return None;
    }

    let reader = BufReader::new(file);
    let mut archive = zip::ZipArchive::new(reader).ok()?;
    let entry = archive.by_name("word/document.xml").ok()?;
    let limited = entry.take(
        max_bytes
            .saturating_mul(2)
            .max(MAX_EXTRACTED_TEXT_BYTES as u64),
    );
    let mut xml_reader = Reader::from_reader(BufReader::new(limited));

    let mut xml_buf = Vec::new();
    let mut out = String::new();

    loop {
        match xml_reader.read_event_into(&mut xml_buf) {
            Ok(Event::Text(event)) => {
                let text = event.xml10_content();
                push_text_segment(&mut out, &text);
            }
            Ok(Event::CData(event)) => {
                let text = event.xml10_content();
                push_text_segment(&mut out, &text);
            }
            Ok(Event::End(event)) => {
                let local = event.name();
                if matches!(local.as_ref(), "w:p" | "w:tr" | "w:tc") {
                    push_separator_space(&mut out);
                }
            }
            Ok(Event::Empty(event)) => {
                let local = event.name();
                if matches!(local.as_ref(), "w:br" | "w:tab") {
                    push_separator_space(&mut out);
                }
            }
            Ok(Event::Eof) => break,
            Err(_) => return None,
            _ => {}
        }

        if out.len() >= MAX_EXTRACTED_TEXT_BYTES {
            break;
        }
        xml_buf.clear();
    }

    Some(out)
}

fn extract_pdf_text(path: &Path, max_bytes: u64) -> Option<String> {
    let file = File::open(path).ok()?;
    let actual_size = file.metadata().ok().map(|m| m.len()).unwrap_or(0);
    if actual_size > max_bytes {
        return None;
    }

    let mut buffer = Vec::new();
    file.take(max_bytes.saturating_add(1))
        .read_to_end(&mut buffer)
        .ok()?;
    if buffer.len() as u64 > max_bytes {
        return None;
    }

    catch_unwind(AssertUnwindSafe(|| extract_pdf_from_bytes(&buffer)))
        .ok()
        .flatten()
}

fn extract_pdf_from_bytes(bytes: &[u8]) -> Option<String> {
    let doc = lopdf::Document::load_mem(bytes).ok()?;
    if doc.is_encrypted() {
        return None;
    }

    let pages = doc.get_pages();
    if pages.is_empty() {
        return None;
    }

    let mut out = String::new();
    for &page_number in pages.keys() {
        if let Ok(page_text) = doc.extract_text(&[page_number]) {
            push_text_segment(&mut out, &page_text);
            push_separator_space(&mut out);
            if out.len() >= MAX_EXTRACTED_TEXT_BYTES {
                break;
            }
        }
    }

    if out.trim().is_empty() {
        None
    } else {
        Some(out)
    }
}

fn push_text_segment(out: &mut String, segment: &str) {
    let trimmed = segment.trim();
    if trimmed.is_empty() {
        return;
    }
    if !out.is_empty() && !out.ends_with(char::is_whitespace) {
        out.push(' ');
    }
    out.push_str(trimmed);
}

fn push_separator_space(out: &mut String) {
    if !out.is_empty() && !out.ends_with(char::is_whitespace) {
        out.push(' ');
    }
}

fn finalize_extracted_text(raw: String) -> Option<String> {
    let mut normalized = String::with_capacity(raw.len().min(MAX_EXTRACTED_TEXT_BYTES));
    let mut prev_space = true;
    for ch in raw.chars() {
        if ch == '\u{FFFD}' {
            continue;
        }
        if ch.is_whitespace() {
            if !prev_space {
                if normalized.len() + 1 > MAX_EXTRACTED_TEXT_BYTES {
                    break;
                }
                normalized.push(' ');
                prev_space = true;
            }
        } else {
            let char_len = ch.len_utf8();
            if normalized.len() + char_len > MAX_EXTRACTED_TEXT_BYTES {
                break;
            }
            normalized.push(ch);
            prev_space = false;
        }
    }

    let trimmed = normalized.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}
