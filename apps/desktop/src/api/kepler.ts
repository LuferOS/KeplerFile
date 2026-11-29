import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { open, save } from "@tauri-apps/plugin-dialog";
import type {
  AiKeyStatusDto,
  AiSettings,
  AiSlot,
  AppStatusDto,
  BatchExecutionReport,
  BatchUndoReport,
  DryRunReport,
  ExclusionKind,
  HistoryEntry,
  HistoryFilter,
  HistoryUpdatedPayload,
  IpcError,
  Rule,
  RulesConfig,
  StatusChangedPayload,
  UpdateCheckResult,
  UpdateProgressPayload,
} from "../types/ipc";

export class KeplerClientError extends Error {
  public readonly code: string;

  constructor(code: string, message: string) {
    super(message);
    this.name = "KeplerClientError";
    this.code = code;
  }
}

export function normalizeIpcError(err: unknown): KeplerClientError {
  if (err instanceof KeplerClientError) {
    return err;
  }
  if (typeof err === "object" && err !== null) {
    const maybe = err as Partial<IpcError>;
    if (typeof maybe.code === "string" && typeof maybe.message === "string") {
      return new KeplerClientError(maybe.code, maybe.message);
    }
  }
  if (err instanceof Error) {
    return new KeplerClientError("CLIENT_ERROR", err.message);
  }
  if (typeof err === "string") {
    return new KeplerClientError("IPC_ERROR", err);
  }
  return new KeplerClientError("UNKNOWN_ERROR", "Ocurrió un error inesperado.");
}

async function invokeTyped<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(command, args);
  } catch (err) {
    throw normalizeIpcError(err);
  }
}

export const keplerApi = {
  getAppStatus: () => invokeTyped<AppStatusDto>("get_app_status"),
  consumePendingOpenDryRun: () => invokeTyped<boolean>("consume_pending_open_dry_run"),
  getConfig: () => invokeTyped<RulesConfig>("get_config"),
  saveConfig: (config: RulesConfig) => invokeTyped<RulesConfig>("save_config", { config }),
  validateRule: (rule: Rule) => invokeTyped<void>("validate_rule", { rule }),
  importRulesJson: (json: string) => invokeTyped<RulesConfig>("import_rules_json", { json }),
  exportRulesJson: () => invokeTyped<string>("export_rules_json"),
  importRulesFromFile: (path: string) =>
    invokeTyped<RulesConfig>("import_rules_from_file", { path }),
  exportRulesToFile: (path: string) => invokeTyped<void>("export_rules_to_file", { path }),
  setWatcherPaused: (paused: boolean) => invokeTyped<boolean>("set_watcher_paused", { paused }),
  runDryRun: (folderId?: string | null) =>
    invokeTyped<DryRunReport[]>("run_dry_run", { folderId: folderId ?? null }),
  executeFolderNow: (folderId: string) =>
    invokeTyped<BatchExecutionReport>("execute_folder_now", { folderId }),
  addFolderExclusion: (folderId: string, kind: ExclusionKind, pattern: string) =>
    invokeTyped<RulesConfig>("add_folder_exclusion", { folderId, kind, pattern }),
  removeFolderExclusion: (folderId: string, exclusionId: string) =>
    invokeTyped<RulesConfig>("remove_folder_exclusion", { folderId, exclusionId }),
  getHistory: (filter?: HistoryFilter) =>
    invokeTyped<HistoryEntry[]>("get_history", { filter: filter ?? null }),
  undoEntry: (entryId: string) => invokeTyped<HistoryEntry>("undo_entry", { entryId }),
  undoBatch: (batchId: string) => invokeTyped<BatchUndoReport>("undo_batch", { batchId }),
  revealInExplorer: (path: string) => invokeTyped<void>("reveal_in_explorer", { path }),
  openDataDir: () => invokeTyped<void>("open_data_dir"),
  openExternalUrl: (url: string) => invokeTyped<void>("open_external_url", { url }),
  getAutostartEnabled: () => invokeTyped<boolean>("get_autostart_enabled"),
  setAutostartEnabled: (enabled: boolean) =>
    invokeTyped<boolean>("set_autostart_enabled", { enabled }),
  setAiApiKey: (slot: AiSlot, apiKey: string) =>
    invokeTyped<AiKeyStatusDto>("set_ai_api_key", { slot, apiKey }),
  clearAiApiKey: (slot: AiSlot) => invokeTyped<AiKeyStatusDto>("clear_ai_api_key", { slot }),
  getAiKeyStatus: (slot: AiSlot) => invokeTyped<AiKeyStatusDto>("get_ai_key_status", { slot }),
  testAiConnection: (slot: AiSlot, aiSettings?: AiSettings) =>
    invokeTyped<string>("test_ai_connection", {
      slot,
      aiSettings: aiSettings ?? null,
    }),
  checkForUpdates: (force: boolean) =>
    invokeTyped<UpdateCheckResult>("check_for_updates", { force }),
  ignoreUpdateVersion: (version: string) =>
    invokeTyped<RulesConfig>("ignore_update_version", { version }),
  installAvailableUpdate: () => invokeTyped<void>("install_available_update"),

  async pickDirectory(
    title = "Seleccionar carpeta",
    defaultPath?: string
  ): Promise<string | null> {
    const selected = await open({
      directory: true,
      multiple: false,
      defaultPath,
      title,
    });
    return typeof selected === "string" ? selected : null;
  },

  async pickFile(
    title = "Seleccionar archivo",
    defaultPath?: string
  ): Promise<string | null> {
    const selected = await open({
      directory: false,
      multiple: false,
      defaultPath,
      title,
    });
    return typeof selected === "string" ? selected : null;
  },

  async pickImportJsonFile(): Promise<string | null> {
    const selected = await open({
      multiple: false,
      title: "Importar configuración de KeplerFile",
      filters: [{ name: "Archivo JSON de configuración", extensions: ["json"] }],
    });
    return typeof selected === "string" ? selected : null;
  },

  async pickExportJsonFile(): Promise<string | null> {
    const selected = await save({
      title: "Exportar configuración de KeplerFile",
      defaultPath: "keplerfile-config.json",
      filters: [{ name: "Archivo JSON de configuración", extensions: ["json"] }],
    });
    return typeof selected === "string" ? selected : null;
  },

  onStatusChanged(handler: (payload: StatusChangedPayload) => void): Promise<UnlistenFn> {
    return listen<StatusChangedPayload>("keplerfile://status-changed", (event) => {
      handler(event.payload);
    });
  },

  onHistoryUpdated(handler: (payload: HistoryUpdatedPayload) => void): Promise<UnlistenFn> {
    return listen<HistoryUpdatedPayload>("keplerfile://history-updated", (event) => {
      handler(event.payload);
    });
  },

  onOpenDryRun(handler: () => void): Promise<UnlistenFn> {
    return listen("keplerfile://open-dry-run", () => {
      handler();
    });
  },

  onUpdateProgress(handler: (payload: UpdateProgressPayload) => void): Promise<UnlistenFn> {
    return listen<UpdateProgressPayload>("keplerfile://update-progress", (event) => {
      handler(event.payload);
    });
  },
};
