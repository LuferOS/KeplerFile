use std::path::{Component, Path, PathBuf};

use globset::{GlobBuilder, GlobMatcher};

use crate::error::CoreError;
use crate::models::{ExclusionEntry, ExclusionKind, WatchedFolder};
use crate::safety::NormalizedWindowsPath;

#[derive(Debug, Clone)]
pub enum CompiledExclusion {
    ExactPath {
        normalized: NormalizedWindowsPath,
    },
    DirectoryTree {
        normalized: NormalizedWindowsPath,
    },
    RelativeSegment {
        folded: String,
    },
    RelativePrefix {
        folded_segments: Vec<String>,
        directory: bool,
    },
    Glob {
        matcher: GlobMatcher,
        match_relative: bool,
    },
}

#[derive(Debug, Clone)]
pub struct ExclusionMatcher {
    folder_root: Option<PathBuf>,
    rules: Vec<CompiledExclusion>,
}

impl ExclusionMatcher {
    pub fn compile(
        folder: &WatchedFolder,
        global_exclusions: &[ExclusionEntry],
    ) -> Result<Self, CoreError> {
        let mut rules = Vec::with_capacity(global_exclusions.len() + folder.exclusions.len());
        let folder_norm = NormalizedWindowsPath::parse(&folder.path).ok();

        for entry in global_exclusions {
            rules.push(compile_entry("global_exclusions", None, None, entry)?);
        }

        let context = format!("folder '{}'", folder.id);
        for entry in &folder.exclusions {
            rules.push(compile_entry(
                &context,
                Some(&folder.path),
                folder_norm.as_ref(),
                entry,
            )?);
        }

        Ok(Self {
            folder_root: Some(folder.path.clone()),
            rules,
        })
    }

    pub fn matches_file(&self, file_path: &Path, relative_path: Option<&Path>) -> bool {
        let file_norm = NormalizedWindowsPath::parse(file_path).ok();
        let file_name = file_path.file_name().and_then(|n| n.to_str());
        let rel_owned = self.resolve_relative_string(file_path, relative_path);

        for rule in &self.rules {
            match rule {
                CompiledExclusion::ExactPath { normalized } => {
                    if let Some(ref norm) = file_norm {
                        if norm == normalized {
                            return true;
                        }
                    }
                }
                CompiledExclusion::DirectoryTree { normalized } => {
                    if let Some(ref norm) = file_norm {
                        if norm.is_same_or_descendant_of(normalized) {
                            return true;
                        }
                    }
                }
                CompiledExclusion::RelativeSegment { folded } => {
                    if let Some(ref rel) = rel_owned {
                        if rel.split('/').any(|seg| seg.eq_ignore_ascii_case(folded)) {
                            return true;
                        }
                    } else if let Some(name) = file_name {
                        if name.eq_ignore_ascii_case(folded) {
                            return true;
                        }
                    }
                }
                CompiledExclusion::RelativePrefix {
                    folded_segments,
                    directory,
                } => {
                    if let Some(ref rel) = rel_owned {
                        let actual: Vec<&str> = rel.split('/').collect();
                        if *directory {
                            if actual.len() >= folded_segments.len()
                                && folded_segments
                                    .iter()
                                    .zip(actual.iter())
                                    .all(|(a, b)| a.eq_ignore_ascii_case(b))
                            {
                                return true;
                            }
                        } else if actual.len() == folded_segments.len()
                            && folded_segments
                                .iter()
                                .zip(actual.iter())
                                .all(|(a, b)| a.eq_ignore_ascii_case(b))
                        {
                            return true;
                        }
                    }
                }
                CompiledExclusion::Glob {
                    matcher,
                    match_relative,
                } => {
                    if *match_relative {
                        if let Some(ref rel) = rel_owned {
                            if matcher.is_match(rel) {
                                return true;
                            }
                        }
                    } else if let Some(name) = file_name {
                        if matcher.is_match(name) {
                            return true;
                        }
                    }
                }
            }
        }
        false
    }

    pub fn matches_directory(&self, dir_path: &Path, relative_path: Option<&Path>) -> bool {
        let dir_norm = NormalizedWindowsPath::parse(dir_path).ok();
        let dir_name = dir_path.file_name().and_then(|n| n.to_str());
        let rel_owned = self.resolve_relative_string(dir_path, relative_path);

        for rule in &self.rules {
            match rule {
                CompiledExclusion::DirectoryTree { normalized } => {
                    if let Some(ref norm) = dir_norm {
                        if norm.is_same_or_descendant_of(normalized) {
                            return true;
                        }
                    }
                }
                CompiledExclusion::RelativeSegment { folded } => {
                    if let Some(ref rel) = rel_owned {
                        if rel.split('/').any(|seg| seg.eq_ignore_ascii_case(folded)) {
                            return true;
                        }
                    } else if let Some(name) = dir_name {
                        if name.eq_ignore_ascii_case(folded) {
                            return true;
                        }
                    }
                }
                CompiledExclusion::RelativePrefix {
                    folded_segments,
                    directory,
                } => {
                    if *directory {
                        if let Some(ref rel) = rel_owned {
                            let actual: Vec<&str> = rel.split('/').collect();
                            if actual.len() >= folded_segments.len()
                                && folded_segments
                                    .iter()
                                    .zip(actual.iter())
                                    .all(|(a, b)| a.eq_ignore_ascii_case(b))
                            {
                                return true;
                            }
                        }
                    }
                }
                CompiledExclusion::Glob {
                    matcher,
                    match_relative,
                } => {
                    if *match_relative {
                        if let Some(ref rel) = rel_owned {
                            if matcher.is_match(rel) {
                                return true;
                            }
                        }
                    } else if let Some(name) = dir_name {
                        if matcher.is_match(name) {
                            return true;
                        }
                    }
                }
                CompiledExclusion::ExactPath { .. } => {}
            }
        }
        false
    }

    fn resolve_relative_string(&self, path: &Path, relative_path: Option<&Path>) -> Option<String> {
        if let Some(rel) = relative_path {
            return Some(rel.to_string_lossy().replace('\\', "/"));
        }
        let root = self.folder_root.as_ref()?;
        let stripped = path.strip_prefix(root).ok()?;
        let text = stripped.to_string_lossy().replace('\\', "/");
        if text.is_empty() {
            None
        } else {
            Some(text)
        }
    }
}

pub fn validate_exclusion_entry(
    context: &str,
    folder_path: Option<&Path>,
    entry: &ExclusionEntry,
) -> Result<(), CoreError> {
    let folder_norm = folder_path.and_then(|p| NormalizedWindowsPath::parse(p).ok());
    compile_entry(context, folder_path, folder_norm.as_ref(), entry).map(|_| ())
}

fn compile_entry(
    context: &str,
    folder_path: Option<&Path>,
    folder_norm: Option<&NormalizedWindowsPath>,
    entry: &ExclusionEntry,
) -> Result<CompiledExclusion, CoreError> {
    if entry.id.trim().is_empty() {
        return Err(CoreError::InvalidExclusion {
            context: context.to_owned(),
            pattern: entry.pattern.clone(),
            reason: "exclusion id cannot be empty".to_owned(),
        });
    }

    let trimmed = entry.pattern.trim();
    if trimmed.is_empty() {
        return Err(CoreError::InvalidExclusion {
            context: context.to_owned(),
            pattern: entry.pattern.clone(),
            reason: "exclusion pattern cannot be empty".to_owned(),
        });
    }

    match entry.kind {
        ExclusionKind::File | ExclusionKind::Directory => {
            if trimmed.contains('*') || trimmed.contains('?') {
                return Err(CoreError::InvalidExclusion {
                    context: context.to_owned(),
                    pattern: entry.pattern.clone(),
                    reason: "wildcard characters require kind 'glob'".to_owned(),
                });
            }
            if contains_parent_traversal(Path::new(trimmed)) {
                return Err(CoreError::InvalidExclusion {
                    context: context.to_owned(),
                    pattern: entry.pattern.clone(),
                    reason: "exclusion path cannot contain '..' traversal".to_owned(),
                });
            }

            let pattern_path = Path::new(trimmed);
            if let (Some(base), Some(base_norm)) = (folder_path, folder_norm) {
                let candidate = if pattern_path.is_absolute() {
                    pattern_path.to_path_buf()
                } else {
                    base.join(pattern_path)
                };
                let candidate_norm = NormalizedWindowsPath::parse(&candidate).map_err(|err| {
                    CoreError::InvalidExclusion {
                        context: context.to_owned(),
                        pattern: entry.pattern.clone(),
                        reason: err.to_string(),
                    }
                })?;
                if !candidate_norm.is_descendant_of(base_norm) {
                    return Err(CoreError::InvalidExclusion {
                        context: context.to_owned(),
                        pattern: entry.pattern.clone(),
                        reason: "excluded path must reside inside the watched folder".to_owned(),
                    });
                }
                Ok(match entry.kind {
                    ExclusionKind::File => CompiledExclusion::ExactPath {
                        normalized: candidate_norm,
                    },
                    ExclusionKind::Directory => CompiledExclusion::DirectoryTree {
                        normalized: candidate_norm,
                    },
                    ExclusionKind::Glob => CompiledExclusion::RelativeSegment {
                        folded: String::new(),
                    },
                })
            } else if pattern_path.is_absolute() {
                let norm = NormalizedWindowsPath::parse(pattern_path).map_err(|err| {
                    CoreError::InvalidExclusion {
                        context: context.to_owned(),
                        pattern: entry.pattern.clone(),
                        reason: err.to_string(),
                    }
                })?;
                Ok(match entry.kind {
                    ExclusionKind::File => CompiledExclusion::ExactPath { normalized: norm },
                    ExclusionKind::Directory => {
                        CompiledExclusion::DirectoryTree { normalized: norm }
                    }
                    ExclusionKind::Glob => CompiledExclusion::RelativeSegment {
                        folded: String::new(),
                    },
                })
            } else {
                let normalized_rel = trimmed.replace('\\', "/");
                if normalized_rel.contains('/') {
                    let segments: Vec<String> = normalized_rel
                        .split('/')
                        .filter(|s| !s.is_empty())
                        .map(|s| s.to_lowercase())
                        .collect();
                    if segments.is_empty() {
                        return Err(CoreError::InvalidExclusion {
                            context: context.to_owned(),
                            pattern: entry.pattern.clone(),
                            reason: "exclusion pattern cannot be empty".to_owned(),
                        });
                    }
                    Ok(CompiledExclusion::RelativePrefix {
                        folded_segments: segments,
                        directory: matches!(entry.kind, ExclusionKind::Directory),
                    })
                } else {
                    Ok(CompiledExclusion::RelativeSegment {
                        folded: trimmed.to_lowercase(),
                    })
                }
            }
        }
        ExclusionKind::Glob => {
            let normalized = trimmed.replace('\\', "/");
            let match_relative = normalized.contains('/');
            let glob = GlobBuilder::new(&normalized)
                .case_insensitive(true)
                .build()
                .map_err(|err| CoreError::InvalidExclusion {
                    context: context.to_owned(),
                    pattern: entry.pattern.clone(),
                    reason: err.to_string(),
                })?;
            Ok(CompiledExclusion::Glob {
                matcher: glob.compile_matcher(),
                match_relative,
            })
        }
    }
}

fn contains_parent_traversal(path: &Path) -> bool {
    path.components()
        .any(|component| matches!(component, Component::ParentDir))
}
