use std::collections::{BTreeMap, BTreeSet};

use crate::error::CoreError;
use crate::models::{RuleAction, RulesConfig, WatchedFolder};
use crate::safety::NormalizedWindowsPath;
use crate::template::{analyze_destination_template, DestinationTemplatePlan};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct GraphEdge {
    target_idx: usize,
    rule_id: String,
    rule_name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VisitState {
    Unvisited,
    Visiting,
    Visited,
}

pub fn detect_rule_cycles(config: &RulesConfig) -> Result<(), CoreError> {
    let mut folder_norms = Vec::with_capacity(config.watched_folders.len());
    let mut folder_id_to_idx: BTreeMap<&str, usize> = BTreeMap::new();

    for (idx, folder) in config.watched_folders.iter().enumerate() {
        let norm = NormalizedWindowsPath::parse(&folder.path).map_err(|reason| {
            CoreError::UnsafeWatchedFolderPath {
                folder_id: folder.id.clone(),
                path: folder.path.clone(),
                reason,
            }
        })?;
        folder_norms.push(norm);
        folder_id_to_idx.insert(folder.id.as_str(), idx);
    }

    let mut adjacency: Vec<BTreeSet<GraphEdge>> =
        vec![BTreeSet::new(); config.watched_folders.len()];

    for rule in &config.rules {
        if !rule.enabled {
            continue;
        }
        let Some(dest_dir) = (match &rule.action {
            RuleAction::Move {
                destination_dir, ..
            }
            | RuleAction::Copy {
                destination_dir, ..
            } => Some(destination_dir),
            RuleAction::Rename { .. } | RuleAction::Trash => None,
        }) else {
            continue;
        };

        let dest_plan = analyze_destination_template(&rule.id, dest_dir)?;
        let dest_static_norm =
            NormalizedWindowsPath::parse(&dest_plan.static_prefix).map_err(|reason| {
                CoreError::UnsafeDestinationPath {
                    rule_id: rule.id.clone(),
                    path: dest_dir.clone(),
                    reason,
                }
            })?;

        let source_indices: Vec<usize> = if rule.folder_ids.is_empty() {
            (0..config.watched_folders.len()).collect()
        } else {
            rule.folder_ids
                .iter()
                .filter_map(|id| folder_id_to_idx.get(id.as_str()).copied())
                .collect()
        };

        let is_copy_action = matches!(rule.action, RuleAction::Copy { .. });

        for (dst_idx, dst_folder) in config.watched_folders.iter().enumerate() {
            if destination_targets_folder(
                &dest_static_norm,
                &dest_plan,
                &folder_norms[dst_idx],
                dst_folder.recursive,
            ) {
                for &src_idx in &source_indices {
                    if is_copy_action
                        && folder_norms[dst_idx].is_same_or_descendant_of(&folder_norms[src_idx])
                    {
                        let src_folder = &config.watched_folders[src_idx];
                        return Err(CoreError::RuleCycleDetected {
                            cycle: vec![
                                format!(
                                    "{} ({}) --[{} (copy)]-->",
                                    src_folder.name,
                                    src_folder.path.display(),
                                    rule.name
                                ),
                                format!("{} ({})", dst_folder.name, dst_folder.path.display()),
                            ],
                        });
                    }
                    adjacency[src_idx].insert(GraphEdge {
                        target_idx: dst_idx,
                        rule_id: rule.id.clone(),
                        rule_name: rule.name.clone(),
                    });
                }
            }
        }
    }

    let mut state = vec![VisitState::Unvisited; config.watched_folders.len()];
    let mut stack: Vec<(usize, Option<GraphEdge>)> = Vec::new();

    for start in 0..config.watched_folders.len() {
        if state[start] == VisitState::Unvisited {
            if let Some(cycle) = dfs_find_cycle(
                start,
                &config.watched_folders,
                &adjacency,
                &mut state,
                &mut stack,
            ) {
                return Err(CoreError::RuleCycleDetected { cycle });
            }
        }
    }

    Ok(())
}

fn destination_targets_folder(
    dest_static_norm: &NormalizedWindowsPath,
    dest_plan: &DestinationTemplatePlan,
    folder_norm: &NormalizedWindowsPath,
    folder_recursive: bool,
) -> bool {
    if !dest_plan.has_placeholders {
        return dest_static_norm == folder_norm
            || (folder_recursive && dest_static_norm.is_descendant_of(folder_norm));
    }

    if folder_norm.is_descendant_of(dest_static_norm) {
        return true;
    }

    if dest_static_norm == folder_norm {
        if folder_recursive {
            return true;
        }
        return can_all_segments_render_empty(dest_plan);
    }

    dest_static_norm.is_descendant_of(folder_norm) && folder_recursive
}

fn can_all_segments_render_empty(plan: &DestinationTemplatePlan) -> bool {
    plan.relative_segments.iter().all(|segment| {
        let probe_path = std::path::Path::new("file");
        let rendered = segment.render_os(
            probe_path,
            1_700_000_000,
            crate::models::EvaluationContext {
                now_unix_secs: 1_700_000_000,
                utc_offset_secs: 0,
            },
        );
        let probe_with_ext = std::path::Path::new("");
        let rendered_empty = segment.render_os(
            probe_with_ext,
            1_700_000_000,
            crate::models::EvaluationContext {
                now_unix_secs: 1_700_000_000,
                utc_offset_secs: 0,
            },
        );
        rendered.is_empty() && rendered_empty.is_empty()
    })
}

fn dfs_find_cycle(
    node: usize,
    folders: &[WatchedFolder],
    adjacency: &[BTreeSet<GraphEdge>],
    state: &mut [VisitState],
    stack: &mut Vec<(usize, Option<GraphEdge>)>,
) -> Option<Vec<String>> {
    state[node] = VisitState::Visiting;
    stack.push((node, None));

    for edge in &adjacency[node] {
        let next = edge.target_idx;
        if let Some(last) = stack.last_mut() {
            last.1 = Some(edge.clone());
        }

        if state[next] == VisitState::Visiting {
            if let Some(pos) = stack.iter().position(|(idx, _)| *idx == next) {
                let mut cycle_labels = Vec::new();
                for (idx, via_edge) in &stack[pos..] {
                    let folder = &folders[*idx];
                    if let Some(edge_info) = via_edge {
                        cycle_labels.push(format!(
                            "{} ({}) --[{}]-->",
                            folder.name,
                            folder.path.display(),
                            edge_info.rule_name
                        ));
                    }
                }
                let closing = &folders[next];
                cycle_labels.push(format!("{} ({})", closing.name, closing.path.display()));
                return Some(cycle_labels);
            }
        } else if state[next] == VisitState::Unvisited {
            if let Some(found) = dfs_find_cycle(next, folders, adjacency, state, stack) {
                return Some(found);
            }
        }
    }

    stack.pop();
    state[node] = VisitState::Visited;
    None
}
