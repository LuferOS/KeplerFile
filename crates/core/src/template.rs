use std::ffi::{OsStr, OsString};
use std::path::{Component, Path, PathBuf};

use crate::error::CoreError;
use crate::models::EvaluationContext;
use crate::safety::{validate_directory_safety, validate_windows_filename_os};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TemplateToken {
    Literal(String),
    Year,
    Month,
    Day,
    Name,
    Ext,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompiledTemplate {
    tokens: Vec<TemplateToken>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DestinationTemplatePlan {
    pub static_prefix: PathBuf,
    pub relative_segments: Vec<CompiledTemplate>,
    pub has_placeholders: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DateParts {
    pub year: i32,
    pub month: u8,
    pub day: u8,
}

pub fn civil_date_from_unix(unix_secs: i64, utc_offset_secs: i32) -> DateParts {
    let local_secs = unix_secs.saturating_add(i64::from(utc_offset_secs));
    let days = local_secs.div_euclid(86_400);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = (y + if m <= 2 { 1 } else { 0 }) as i32;
    let month = m as u8;
    let day = d as u8;
    DateParts { year, month, day }
}

impl CompiledTemplate {
    pub fn parse(rule_id: &str, template: &str) -> Result<Self, CoreError> {
        if template.trim().is_empty() {
            return Err(CoreError::InvalidTemplate {
                rule_id: rule_id.to_owned(),
                template: template.to_owned(),
                reason: "template cannot be empty".to_owned(),
            });
        }

        let mut tokens = Vec::new();
        let mut rest = template;

        while !rest.is_empty() {
            if let Some(open_idx) = rest.find('{') {
                if open_idx > 0 {
                    let literal = &rest[..open_idx];
                    if literal.contains('}') {
                        return Err(CoreError::InvalidTemplate {
                            rule_id: rule_id.to_owned(),
                            template: template.to_owned(),
                            reason: "unmatched '}' in template".to_owned(),
                        });
                    }
                    tokens.push(TemplateToken::Literal(literal.to_owned()));
                }
                let after_open = &rest[open_idx + 1..];
                let Some(close_idx) = after_open.find('}') else {
                    return Err(CoreError::InvalidTemplate {
                        rule_id: rule_id.to_owned(),
                        template: template.to_owned(),
                        reason: "unclosed '{' in template".to_owned(),
                    });
                };
                let key = &after_open[..close_idx];
                if key.contains('{') {
                    return Err(CoreError::InvalidTemplate {
                        rule_id: rule_id.to_owned(),
                        template: template.to_owned(),
                        reason: "nested '{' inside placeholder".to_owned(),
                    });
                }
                let token = match key {
                    "year" => TemplateToken::Year,
                    "month" => TemplateToken::Month,
                    "day" => TemplateToken::Day,
                    "name" => TemplateToken::Name,
                    "ext" => TemplateToken::Ext,
                    _ => {
                        return Err(CoreError::InvalidTemplate {
                            rule_id: rule_id.to_owned(),
                            template: template.to_owned(),
                            reason: format!("unknown placeholder '{{{key}}}'"),
                        });
                    }
                };
                tokens.push(token);
                rest = &after_open[close_idx + 1..];
            } else {
                if rest.contains('}') {
                    return Err(CoreError::InvalidTemplate {
                        rule_id: rule_id.to_owned(),
                        template: template.to_owned(),
                        reason: "unmatched '}' in template".to_owned(),
                    });
                }
                tokens.push(TemplateToken::Literal(rest.to_owned()));
                break;
            }
        }

        Ok(Self { tokens })
    }

    pub fn parse_filename(rule_id: &str, template: &str) -> Result<Self, CoreError> {
        let compiled = Self::parse(rule_id, template)?;
        for token in &compiled.tokens {
            if let TemplateToken::Literal(lit) = token {
                if lit.contains('/')
                    || lit.contains('\\')
                    || lit.chars().any(|c| {
                        (c as u32) < 32 || ['<', '>', ':', '"', '|', '?', '*'].contains(&c)
                    })
                {
                    return Err(CoreError::InvalidTemplate {
                        rule_id: rule_id.to_owned(),
                        template: template.to_owned(),
                        reason: "filename template contains invalid Windows filename characters"
                            .to_owned(),
                    });
                }
            }
        }
        if compiled
            .tokens
            .iter()
            .all(|t| matches!(t, TemplateToken::Literal(_)))
        {
            let literal_name = template;
            if literal_name == "." || literal_name == ".." {
                return Err(CoreError::InvalidTemplate {
                    rule_id: rule_id.to_owned(),
                    template: template.to_owned(),
                    reason: "filename template cannot be '.' or '..'".to_owned(),
                });
            }
        }
        Ok(compiled)
    }

    pub fn render_os(
        &self,
        source_path: &Path,
        modified_unix_secs: i64,
        context: EvaluationContext,
    ) -> OsString {
        let date = civil_date_from_unix(
            if modified_unix_secs == 0 {
                context.now_unix_secs
            } else {
                modified_unix_secs
            },
            context.utc_offset_secs,
        );
        let stem = source_path.file_stem().unwrap_or_else(|| OsStr::new(""));
        let ext = source_path.extension().unwrap_or_else(|| OsStr::new(""));
        let ext_empty = ext.is_empty();

        let mut output = OsString::new();
        for (idx, token) in self.tokens.iter().enumerate() {
            match token {
                TemplateToken::Literal(lit) => {
                    let next_is_empty_ext = ext_empty
                        && matches!(self.tokens.get(idx + 1), Some(TemplateToken::Ext))
                        && lit.ends_with('.');
                    if next_is_empty_ext {
                        output.push(&lit[..lit.len() - 1]);
                    } else {
                        output.push(lit);
                    }
                }
                TemplateToken::Year => {
                    output.push(format!("{:04}", date.year));
                }
                TemplateToken::Month => {
                    output.push(format!("{:02}", date.month));
                }
                TemplateToken::Day => {
                    output.push(format!("{:02}", date.day));
                }
                TemplateToken::Name => {
                    output.push(stem);
                }
                TemplateToken::Ext => {
                    output.push(ext);
                }
            }
        }

        trim_trailing_dots_and_spaces_os(output)
    }
}

pub fn analyze_destination_template(
    rule_id: &str,
    destination_dir: &Path,
) -> Result<DestinationTemplatePlan, CoreError> {
    let Some(raw_str) = destination_dir.to_str() else {
        validate_directory_safety(destination_dir).map_err(|reason| {
            CoreError::UnsafeDestinationPath {
                rule_id: rule_id.to_owned(),
                path: destination_dir.to_path_buf(),
                reason,
            }
        })?;
        return Ok(DestinationTemplatePlan {
            static_prefix: destination_dir.to_path_buf(),
            relative_segments: Vec::new(),
            has_placeholders: false,
        });
    };

    if !raw_str.contains('{') && !raw_str.contains('}') {
        validate_directory_safety(destination_dir).map_err(|reason| {
            CoreError::UnsafeDestinationPath {
                rule_id: rule_id.to_owned(),
                path: destination_dir.to_path_buf(),
                reason,
            }
        })?;
        return Ok(DestinationTemplatePlan {
            static_prefix: destination_dir.to_path_buf(),
            relative_segments: Vec::new(),
            has_placeholders: false,
        });
    }

    let mut static_prefix = PathBuf::new();
    let mut relative_segments = Vec::new();
    let mut hit_template = false;

    for component in destination_dir.components() {
        match component {
            Component::Prefix(_) | Component::RootDir => {
                static_prefix.push(component.as_os_str());
            }
            Component::CurDir => {}
            Component::ParentDir => {
                if hit_template {
                    return Err(CoreError::InvalidTemplate {
                        rule_id: rule_id.to_owned(),
                        template: raw_str.to_owned(),
                        reason: "destination template cannot contain '..' after placeholder"
                            .to_owned(),
                    });
                }
                if !static_prefix.pop() {
                    return Err(CoreError::UnsafeDestinationPath {
                        rule_id: rule_id.to_owned(),
                        path: destination_dir.to_path_buf(),
                        reason: crate::error::PathSafetyViolation::TraversalAboveRoot,
                    });
                }
            }
            Component::Normal(seg) => {
                let seg_str = seg.to_string_lossy();
                if hit_template || seg_str.contains('{') || seg_str.contains('}') {
                    hit_template = true;
                    let compiled = CompiledTemplate::parse_filename(rule_id, &seg_str)?;
                    relative_segments.push(compiled);
                } else {
                    static_prefix.push(seg);
                }
            }
        }
    }

    validate_directory_safety(&static_prefix).map_err(|reason| {
        CoreError::UnsafeDestinationPath {
            rule_id: rule_id.to_owned(),
            path: destination_dir.to_path_buf(),
            reason,
        }
    })?;

    Ok(DestinationTemplatePlan {
        static_prefix,
        relative_segments,
        has_placeholders: true,
    })
}

pub fn render_destination_dir(
    plan: &DestinationTemplatePlan,
    source_path: &Path,
    modified_unix_secs: i64,
    context: EvaluationContext,
) -> Result<PathBuf, crate::error::PathSafetyViolation> {
    let mut path = plan.static_prefix.clone();
    for segment_tpl in &plan.relative_segments {
        let rendered = segment_tpl.render_os(source_path, modified_unix_secs, context);
        if rendered.is_empty() {
            continue;
        }
        validate_windows_filename_os(&rendered)?;
        path.push(rendered);
    }
    validate_directory_safety(&path)?;
    Ok(path)
}

pub fn render_filename(
    template: &CompiledTemplate,
    source_path: &Path,
    modified_unix_secs: i64,
    context: EvaluationContext,
) -> Result<OsString, crate::error::PathSafetyViolation> {
    let rendered = template.render_os(source_path, modified_unix_secs, context);
    validate_windows_filename_os(&rendered)?;
    Ok(rendered)
}

fn trim_trailing_dots_and_spaces_os(value: OsString) -> OsString {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::{OsStrExt, OsStringExt};
        let mut wide: Vec<u16> = value.encode_wide().collect();
        while let Some(&last) = wide.last() {
            if last == u16::from(b'.') || last == u16::from(b' ') {
                wide.pop();
            } else {
                break;
            }
        }
        OsString::from_wide(&wide)
    }
    #[cfg(not(windows))]
    {
        let s = value.to_string_lossy();
        let trimmed = s.trim_end_matches(['.', ' ']);
        OsString::from(trimmed)
    }
}
