export interface IpcError {
  code: string;
  message: string;
}

export type MatchMode = "AND" | "OR";

export type TextOperator = "contains" | "starts_with" | "ends_with" | "equals";

export type ComparisonOperator =
  | "greater_than"
  | "greater_or_equal"
  | "less_than"
  | "less_or_equal"
  | "equal";

export type SizeUnit = "bytes" | "kilobytes" | "megabytes" | "gigabytes";

export type ExclusionKind = "file" | "directory" | "glob";

export interface ExclusionEntry {
  id: string;
  kind: ExclusionKind;
  pattern: string;
}

export type OrganizationMode =
  | "manual_rules"
  | "by_category"
  | "by_date"
  | "by_topic_cluster"
  | "ai_organized"
  | "combined";

export type CombinedPipeline =
  | "manual_then_category"
  | "manual_then_date"
  | "manual_then_topic"
  | "manual_then_ai"
  | "category_then_date"
  | "topic_then_date"
  | "manual_then_category_date"
  | "manual_then_topic_date";

export type AiProviderKind = "gemini" | "open_ai" | "open_ai_compatible";

export type AiPipelineMode = "single_stage" | "dual_stage";

export type AiSlot = "primary" | "secondary";

export interface AiProviderConfig {
  provider_kind: AiProviderKind;
  base_url: string;
  model: string;
  custom_instructions: string;
}

export interface AiSettings {
  enabled: boolean;
  pipeline_mode: AiPipelineMode;
  primary_provider: AiProviderConfig;
  secondary_provider: AiProviderConfig | null;
  send_document_content: boolean;
  max_chars_per_file: number;
  max_files_per_batch: number;
  allow_auto_watcher_ai: boolean;
  timeout_secs: number;
}

export interface AiKeyStatusDto {
  slot: AiSlot;
  has_api_key: boolean;
  masked_hint: string | null;
}

export interface UpdateCheckResult {
  available: boolean;
  current_version: string;
  version: string | null;
  notes: string | null;
  pub_date: string | null;
  ignored: boolean;
}

export type UpdateProgressStage = "downloading" | "verifying" | "installing";

export interface UpdateProgressPayload {
  stage: UpdateProgressStage;
  downloaded_bytes: number;
  total_bytes: number | null;
}

export type DateFormatOption = "YYYY" | "YYYY-MM" | "YYYY/MM" | "YYYY/MM/DD";

export type DateCriterion = "modified" | "created";

export type TopicFallbackStrategy =
  | "leave_untouched"
  | "fallback_category"
  | "fallback_date";

export interface CategoryDefinition {
  id: string;
  name: string;
  folder_name: string;
  extensions: string[];
  keywords: string[];
  enabled: boolean;
}

export interface OrganizationSettings {
  mode: OrganizationMode;
  combined_pipeline: CombinedPipeline;
  enable_content_scan: boolean;
  max_content_scan_mb: number;
  date_format: DateFormatOption;
  date_criterion: DateCriterion;
  min_topic_group_size: number;
  topic_fallback: TopicFallbackStrategy;
  categories: CategoryDefinition[];
}

export interface FolderOrganizationOverride {
  mode: OrganizationMode;
  combined_pipeline?: CombinedPipeline | null;
  date_format?: DateFormatOption | null;
  date_criterion?: DateCriterion | null;
  min_topic_group_size?: number | null;
  topic_fallback?: TopicFallbackStrategy | null;
}

export type Condition =
  | {
      type: "extension";
      values: string[];
      negate: boolean;
    }
  | {
      type: "name_text";
      operator: TextOperator;
      value: string;
      case_sensitive: boolean;
      negate: boolean;
    }
  | {
      type: "glob";
      pattern: string;
      case_sensitive: boolean;
      negate: boolean;
    }
  | {
      type: "regex";
      pattern: string;
      case_sensitive: boolean;
      negate: boolean;
    }
  | {
      type: "size";
      operator: ComparisonOperator;
      value: number;
      unit: SizeUnit;
    }
  | {
      type: "age_days";
      operator: ComparisonOperator;
      days: number;
    };

export type RuleAction =
  | {
      type: "move";
      destination_dir: string;
      rename_template: string | null;
    }
  | {
      type: "copy";
      destination_dir: string;
      rename_template: string | null;
    }
  | {
      type: "rename";
      template: string;
    }
  | {
      type: "trash";
    };

export interface WatchedFolder {
  id: string;
  name: string;
  path: string;
  enabled: boolean;
  recursive: boolean;
  exclusions: ExclusionEntry[];
  organization_override: FolderOrganizationOverride | null;
}

export interface Rule {
  id: string;
  name: string;
  enabled: boolean;
  folder_ids: string[];
  priority: number;
  match_mode: MatchMode;
  conditions: Condition[];
  action: RuleAction;
  stop_on_match: boolean;
}

export interface RulesConfig {
  schema_version: number;
  global_paused: boolean;
  watched_folders: WatchedFolder[];
  rules: Rule[];
  global_exclusions: ExclusionEntry[];
  organization: OrganizationSettings;
  ai: AiSettings;
  ignored_update_version: string | null;
  debounce_ms: number;
  confirm_before_apply: boolean;
}

export type PlannedActionKind = "move" | "copy" | "rename" | "trash";

export interface PlannedAction {
  rule_id: string;
  rule_name: string;
  action_kind: PlannedActionKind;
  source_path: string;
  destination_path: string | null;
  intended_destination_path: string | null;
  collision_resolved: boolean;
  file_size: number;
  reason_label: string | null;
}

export type SkipReason =
  | { reason: "paused" }
  | { reason: "folder_disabled" }
  | { reason: "directory" }
  | { reason: "symlink_or_reparse_point" }
  | { reason: "temp_download_extension" }
  | { reason: "excluded"; detail: string }
  | { reason: "protected_source_path"; detail: string }
  | { reason: "blocked_destination"; detail: string }
  | { reason: "invalid_template_render"; detail: string }
  | { reason: "no_matching_rule" }
  | { reason: "destination_unchanged" };

export interface SkippedFile {
  path: string;
  reason: SkipReason;
}

export interface DryRunReport {
  folder_id: string;
  folder_path: string;
  scanned_files: number;
  planned_actions: PlannedAction[];
  skipped_files: SkippedFile[];
}

export type HistoryStatus = "applied" | "undone" | "manual_recycle_bin" | "failed";

export interface HistoryEntry {
  id: string;
  batch_id: string;
  folder_id: string;
  folder_name: string;
  rule_id: string;
  rule_name: string;
  strategy_label: string;
  action_type: PlannedActionKind;
  source_path: string;
  dest_path: string | null;
  file_size: number;
  modified_at: number;
  timestamp: number;
  status: HistoryStatus;
}

export interface HistoryFilter {
  folder_id?: string | null;
  rule_id?: string | null;
  batch_id?: string | null;
  status?: HistoryStatus | null;
  action_type?: PlannedActionKind | null;
  query?: string | null;
  date_from?: number | null;
  date_to?: number | null;
  limit?: number | null;
  offset?: number | null;
}

export interface LockedFileSkipped {
  path: string;
  attempts: number;
}

export interface BatchExecutionReport {
  batch_id: string;
  executed: HistoryEntry[];
  locked_files: LockedFileSkipped[];
}

export interface BatchUndoReport {
  batch_id: string;
  reverted: HistoryEntry[];
  manual_recycle_bin: HistoryEntry[];
}

export interface AppStatusDto {
  global_paused: boolean;
  watched_folder_count: number;
  active_rule_count: number;
  overflow_recoveries: number;
  suppressed_echo_entries: number;
  autostart_enabled: boolean;
  data_dir: string;
  rules_path: string;
  history_db_path: string;
}

export interface StatusChangedPayload {
  global_paused: boolean;
}

export interface HistoryUpdatedPayload {
  reason: string;
}

export type ThemeMode = "system" | "light" | "dark";

export type NavTab = "dashboard" | "folders" | "rules" | "simulator" | "history" | "settings";
