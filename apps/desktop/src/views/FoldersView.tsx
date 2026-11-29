import { useState } from "react";
import {
  AlertCircle,
  ChevronDown,
  ChevronRight,
  FileX,
  FlaskConical,
  FolderPlus,
  FolderX,
  Play,
  Plus,
  ShieldBan,
  SlidersHorizontal,
  Trash2,
  X,
} from "lucide-react";
import { keplerApi, normalizeIpcError } from "../api/kepler";
import { ExclusionKindBadge } from "../components/Badges";
import { ConfirmDialog } from "../components/ConfirmDialog";
import type {
  CombinedPipeline,
  DateCriterion,
  DateFormatOption,
  FolderOrganizationOverride,
  OrganizationMode,
  RulesConfig,
  TopicFallbackStrategy,
  WatchedFolder,
} from "../types/ipc";
import {
  folderNameFromPath,
  translateCombinedPipeline,
  translateDateCriterion,
  translateDateFormat,
  translateOrganizationMode,
  translateTopicFallback,
} from "../utils/format";

interface FoldersViewProps {
  config: RulesConfig;
  onSaveConfig: (next: RulesConfig, successTitle: string) => Promise<void>;
  onConfigReplaced: (saved: RulesConfig, successTitle: string) => void;
  onSimulateFolder: (folderId: string) => void;
  onExecuteFolderNow: (folderId: string) => Promise<void>;
  onNotifyError: (code: string, message: string) => void;
}

export function FoldersView({
  config,
  onSaveConfig,
  onConfigReplaced,
  onSimulateFolder,
  onExecuteFolderNow,
  onNotifyError,
}: FoldersViewProps) {
  const [inlineError, setInlineError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [expandedIds, setExpandedIds] = useState<Record<string, boolean>>({});
  const [globInputs, setGlobInputs] = useState<Record<string, string>>({});
  const [executeTarget, setExecuteTarget] = useState<WatchedFolder | null>(null);
  const [removeTarget, setRemoveTarget] = useState<WatchedFolder | null>(null);

  const toggleExpanded = (folderId: string) => {
    setExpandedIds((prev) => ({ ...prev, [folderId]: !prev[folderId] }));
  };

  const handleAddFolder = async () => {
    setInlineError(null);
    try {
      const selected = await keplerApi.pickDirectory(
        "Seleccionar carpeta para vigilar"
      );
      if (!selected) {
        return;
      }

      const duplicate = config.watched_folders.some(
        (f) => f.path.toLowerCase() === selected.toLowerCase()
      );
      if (duplicate) {
        setInlineError("Esa carpeta ya está registrada en KeplerFile.");
        return;
      }

      const newFolder: WatchedFolder = {
        id: crypto.randomUUID(),
        name: folderNameFromPath(selected),
        path: selected,
        enabled: true,
        recursive: false,
        exclusions: [],
        organization_override: null,
      };

      setBusy(true);
      const next: RulesConfig = {
        ...config,
        watched_folders: [...config.watched_folders, newFolder],
      };
      await onSaveConfig(next, "Carpeta vigilada agregada");
    } catch (err) {
      const ipc = normalizeIpcError(err);
      setInlineError(`[${ipc.code}] ${ipc.message}`);
    } finally {
      setBusy(false);
    }
  };

  const handleUpdateFolder = async (
    folderId: string,
    patch: Partial<WatchedFolder>,
    title: string
  ) => {
    setInlineError(null);
    setBusy(true);
    try {
      const next: RulesConfig = {
        ...config,
        watched_folders: config.watched_folders.map((folder) =>
          folder.id === folderId ? { ...folder, ...patch } : folder
        ),
      };
      await onSaveConfig(next, title);
    } catch (err) {
      const ipc = normalizeIpcError(err);
      setInlineError(`[${ipc.code}] ${ipc.message}`);
    } finally {
      setBusy(false);
    }
  };

  const handleAddFileExclusion = async (folder: WatchedFolder) => {
    setInlineError(null);
    try {
      const selected = await keplerApi.pickFile(
        `Seleccionar archivo dentro de "${folder.name}" para excluir`,
        folder.path
      );
      if (!selected) {
        return;
      }
      setBusy(true);
      const updated = await keplerApi.addFolderExclusion(folder.id, "file", selected);
      onConfigReplaced(updated, "Archivo excluido");
    } catch (err) {
      const ipc = normalizeIpcError(err);
      setInlineError(`[${ipc.code}] ${ipc.message}`);
      onNotifyError(ipc.code, ipc.message);
    } finally {
      setBusy(false);
    }
  };

  const handleAddDirectoryExclusion = async (folder: WatchedFolder) => {
    setInlineError(null);
    try {
      const selected = await keplerApi.pickDirectory(
        `Seleccionar subcarpeta dentro de "${folder.name}" para excluir`,
        folder.path
      );
      if (!selected) {
        return;
      }
      setBusy(true);
      const updated = await keplerApi.addFolderExclusion(
        folder.id,
        "directory",
        selected
      );
      onConfigReplaced(updated, "Subcarpeta excluida");
    } catch (err) {
      const ipc = normalizeIpcError(err);
      setInlineError(`[${ipc.code}] ${ipc.message}`);
      onNotifyError(ipc.code, ipc.message);
    } finally {
      setBusy(false);
    }
  };

  const handleAddGlobExclusion = async (folderId: string) => {
    const raw = (globInputs[folderId] ?? "").trim();
    if (!raw) {
      setInlineError("Escribe un patrón glob (por ejemplo: *.bak o privado/**).");
      return;
    }
    setInlineError(null);
    setBusy(true);
    try {
      const updated = await keplerApi.addFolderExclusion(folderId, "glob", raw);
      onConfigReplaced(updated, "Patrón de exclusión agregado");
      setGlobInputs((prev) => ({ ...prev, [folderId]: "" }));
    } catch (err) {
      const ipc = normalizeIpcError(err);
      setInlineError(`[${ipc.code}] ${ipc.message}`);
      onNotifyError(ipc.code, ipc.message);
    } finally {
      setBusy(false);
    }
  };

  const handleRemoveExclusion = async (folderId: string, exclusionId: string) => {
    setInlineError(null);
    setBusy(true);
    try {
      const updated = await keplerApi.removeFolderExclusion(folderId, exclusionId);
      onConfigReplaced(updated, "Exclusión eliminada");
    } catch (err) {
      const ipc = normalizeIpcError(err);
      setInlineError(`[${ipc.code}] ${ipc.message}`);
      onNotifyError(ipc.code, ipc.message);
    } finally {
      setBusy(false);
    }
  };

  const handleChangeLocalMode = (folder: WatchedFolder, value: string) => {
    if (value === "inherit") {
      void handleUpdateFolder(
        folder.id,
        { organization_override: null },
        "Modo de carpeta restablecido al global"
      );
      return;
    }
    const mode = value as OrganizationMode;
    const current = folder.organization_override;
    const nextOverride: FolderOrganizationOverride = {
      mode,
      combined_pipeline:
        current?.combined_pipeline ?? config.organization.combined_pipeline,
      date_format: current?.date_format ?? config.organization.date_format,
      date_criterion: current?.date_criterion ?? config.organization.date_criterion,
      min_topic_group_size:
        current?.min_topic_group_size ?? config.organization.min_topic_group_size,
      topic_fallback: current?.topic_fallback ?? config.organization.topic_fallback,
    };
    void handleUpdateFolder(
      folder.id,
      { organization_override: nextOverride },
      "Modo de organización local actualizado"
    );
  };

  const handlePatchLocalOverride = (
    folder: WatchedFolder,
    patch: Partial<FolderOrganizationOverride>
  ) => {
    if (!folder.organization_override) {
      return;
    }
    void handleUpdateFolder(
      folder.id,
      {
        organization_override: {
          ...folder.organization_override,
          ...patch,
        },
      },
      "Preferencias locales de organización actualizadas"
    );
  };

  const handleConfirmRemove = async () => {
    if (!removeTarget) {
      return;
    }
    setInlineError(null);
    setBusy(true);
    try {
      const remainingFolders = config.watched_folders.filter(
        (f) => f.id !== removeTarget.id
      );
      const updatedRules = config.rules.map((rule) => {
        if (!rule.folder_ids.includes(removeTarget.id)) {
          return rule;
        }
        const filteredIds = rule.folder_ids.filter(
          (id) => id !== removeTarget.id
        );
        if (filteredIds.length === 0) {
          return {
            ...rule,
            enabled: false,
            folder_ids: [],
          };
        }
        return {
          ...rule,
          folder_ids: filteredIds,
        };
      });

      const next: RulesConfig = {
        ...config,
        watched_folders: remainingFolders,
        rules: updatedRules,
      };
      await onSaveConfig(next, "Carpeta eliminada de la vigilancia");
      setRemoveTarget(null);
    } catch (err) {
      const ipc = normalizeIpcError(err);
      setInlineError(`[${ipc.code}] ${ipc.message}`);
    } finally {
      setBusy(false);
    }
  };

  const handleRequestExecute = async (folder: WatchedFolder) => {
    if (!config.confirm_before_apply) {
      setBusy(true);
      try {
        await onExecuteFolderNow(folder.id);
      } finally {
        setBusy(false);
      }
      return;
    }
    setExecuteTarget(folder);
  };

  const handleConfirmExecute = async () => {
    if (!executeTarget) {
      return;
    }
    setBusy(true);
    try {
      await onExecuteFolderNow(executeTarget.id);
      setExecuteTarget(null);
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="space-y-6">
      <div className="flex flex-col sm:flex-row sm:items-center sm:justify-between gap-4">
        <div>
          <h1 className="text-2xl font-semibold tracking-tight text-slate-900 dark:text-zinc-100">
            Carpetas vigiladas
          </h1>
          <p className="mt-1 text-sm text-slate-600 dark:text-zinc-400">
            Configura rutas locales, exclusiones granulares y modos inteligentes por carpeta.
          </p>
        </div>

        <button
          type="button"
          disabled={busy}
          onClick={() => void handleAddFolder()}
          className="inline-flex items-center gap-2 rounded-lg bg-sky-600 hover:bg-sky-700 dark:bg-sky-600 dark:hover:bg-sky-500 px-4 py-2 text-sm font-medium text-white shadow-xs disabled:opacity-50 transition-colors"
        >
          <FolderPlus className="h-4 w-4" />
          <span>Agregar carpeta</span>
        </button>
      </div>

      {inlineError ? (
        <div className="flex items-start gap-3 rounded-xl border border-rose-200 dark:border-rose-900/70 bg-rose-50 dark:bg-rose-950/50 p-4 text-sm text-rose-800 dark:text-rose-200">
          <AlertCircle className="h-5 w-5 shrink-0 mt-0.5 text-rose-600 dark:text-rose-400" />
          <div className="flex-1">
            <p className="font-semibold">Validación de carpeta / exclusión</p>
            <p className="mt-0.5 text-xs leading-relaxed">{inlineError}</p>
          </div>
          <button
            type="button"
            onClick={() => setInlineError(null)}
            className="text-rose-500 hover:text-rose-700 dark:hover:text-rose-300"
          >
            <X className="h-4 w-4" />
          </button>
        </div>
      ) : null}

      {config.watched_folders.length === 0 ? (
        <div className="rounded-xl border border-dashed border-slate-300 dark:border-zinc-700 bg-white/60 dark:bg-zinc-900/60 p-10 text-center">
          <p className="text-sm font-medium text-slate-700 dark:text-zinc-300">
            No hay carpetas vigiladas configuradas todavía
          </p>
          <p className="mt-1 text-xs text-slate-500 dark:text-zinc-400">
            Haz clic en &quot;Agregar carpeta&quot; para seleccionar tu carpeta de Descargas o Documentos.
          </p>
        </div>
      ) : (
        <div className="space-y-3.5">
          {config.watched_folders.map((folder) => {
            const isExpanded = Boolean(expandedIds[folder.id]);
            const effectiveMode =
              folder.organization_override?.mode ?? config.organization.mode;
            const localOverride = folder.organization_override;
            const showDateFields =
              localOverride !== null &&
              (localOverride.mode === "by_date" ||
                (localOverride.mode === "combined" &&
                  (localOverride.combined_pipeline === "manual_then_date" ||
                    localOverride.combined_pipeline === "category_then_date" ||
                    localOverride.combined_pipeline === "topic_then_date" ||
                    localOverride.combined_pipeline ===
                      "manual_then_category_date" ||
                    localOverride.combined_pipeline ===
                      "manual_then_topic_date")));
            const showTopicFields =
              localOverride !== null &&
              (localOverride.mode === "by_topic_cluster" ||
                (localOverride.mode === "combined" &&
                  (localOverride.combined_pipeline === "manual_then_topic" ||
                    localOverride.combined_pipeline === "topic_then_date" ||
                    localOverride.combined_pipeline === "manual_then_topic_date")));
            const effectivePipeline =
              localOverride?.combined_pipeline ??
              config.organization.combined_pipeline;
            const folderUsesAi =
              effectiveMode === "ai_organized" ||
              (effectiveMode === "combined" &&
                effectivePipeline === "manual_then_ai");

            return (
              <div
                key={folder.id}
                className="rounded-xl border border-slate-200/90 dark:border-zinc-800 bg-white dark:bg-zinc-900 shadow-xs overflow-hidden"
              >
                <div className="p-4">
                  <div className="flex flex-col lg:flex-row lg:items-center justify-between gap-4">
                    <div className="min-w-0 flex-1 space-y-2">
                      <div className="flex flex-wrap items-center gap-3">
                        <input
                          type="text"
                          defaultValue={folder.name}
                          aria-label="Nombre visible de la carpeta"
                          onBlur={(event) => {
                            const trimmed = event.target.value.trim();
                            if (trimmed && trimmed !== folder.name) {
                              void handleUpdateFolder(
                                folder.id,
                                { name: trimmed },
                                "Nombre de carpeta actualizado"
                              );
                            } else {
                              event.target.value = folder.name;
                            }
                          }}
                          className="rounded-lg border border-slate-200 dark:border-zinc-700 bg-slate-50 dark:bg-zinc-950 px-2.5 py-1 text-sm font-semibold text-slate-900 dark:text-zinc-100 focus:outline-none focus:ring-2 focus:ring-sky-500"
                        />

                        <label className="inline-flex items-center gap-2 text-xs font-medium text-slate-700 dark:text-zinc-300 cursor-pointer">
                          <input
                            type="checkbox"
                            checked={folder.enabled}
                            disabled={busy}
                            onChange={(event) =>
                              void handleUpdateFolder(
                                folder.id,
                                { enabled: event.target.checked },
                                event.target.checked
                                  ? "Carpeta activada"
                                  : "Carpeta pausada"
                              )
                            }
                            className="h-4 w-4 rounded border-slate-300 text-sky-600 focus:ring-sky-500"
                          />
                          <span>{folder.enabled ? "Activa" : "Pausada"}</span>
                        </label>

                        <label className="inline-flex items-center gap-2 text-xs font-medium text-slate-700 dark:text-zinc-300 cursor-pointer">
                          <input
                            type="checkbox"
                            checked={folder.recursive}
                            disabled={busy}
                            onChange={(event) =>
                              void handleUpdateFolder(
                                folder.id,
                                { recursive: event.target.checked },
                                "Modo recursivo actualizado"
                              )
                            }
                            className="h-4 w-4 rounded border-slate-300 text-sky-600 focus:ring-sky-500"
                          />
                          <span>Subcarpetas</span>
                        </label>

                        <span className="inline-flex items-center gap-1 rounded-md border border-slate-200 dark:border-zinc-700 bg-slate-50 dark:bg-zinc-800 px-2 py-0.5 text-[11px] font-medium text-slate-700 dark:text-zinc-300">
                          {localOverride ? "Local:" : "Global:"}{" "}
                          {translateOrganizationMode(effectiveMode)}
                        </span>

                        {folder.exclusions.length > 0 ? (
                          <span className="inline-flex items-center gap-1 rounded-md border border-amber-200 dark:border-amber-900 bg-amber-50 dark:bg-amber-950/50 px-2 py-0.5 text-[11px] font-medium text-amber-700 dark:text-amber-300">
                            <ShieldBan className="h-3 w-3" />
                            <span>{folder.exclusions.length} exclusiones</span>
                          </span>
                        ) : null}
                      </div>

                      <p className="text-xs font-mono text-slate-500 dark:text-zinc-400 break-all">
                        {folder.path}
                      </p>
                    </div>

                    <div className="flex flex-wrap items-center gap-2 shrink-0">
                      <button
                        type="button"
                        onClick={() => toggleExpanded(folder.id)}
                        className={`inline-flex items-center gap-1.5 rounded-lg border px-3 py-1.5 text-xs font-medium transition-colors ${
                          isExpanded
                            ? "border-sky-300 bg-sky-50 text-sky-700 dark:border-sky-800 dark:bg-sky-950/60 dark:text-sky-300"
                            : "border-slate-200 dark:border-zinc-700 bg-white dark:bg-zinc-800 text-slate-700 dark:text-zinc-200 hover:bg-slate-50 dark:hover:bg-zinc-700"
                        }`}
                      >
                        <SlidersHorizontal className="h-3.5 w-3.5" />
                        <span>Exclusiones y modo</span>
                        {isExpanded ? (
                          <ChevronDown className="h-3.5 w-3.5" />
                        ) : (
                          <ChevronRight className="h-3.5 w-3.5" />
                        )}
                      </button>

                      <button
                        type="button"
                        onClick={() => onSimulateFolder(folder.id)}
                        className="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 dark:border-zinc-700 bg-white dark:bg-zinc-800 px-3 py-1.5 text-xs font-medium text-slate-700 dark:text-zinc-200 hover:bg-slate-50 dark:hover:bg-zinc-700 transition-colors"
                      >
                        <FlaskConical className="h-3.5 w-3.5 text-sky-600 dark:text-sky-400" />
                        <span>Simular</span>
                      </button>

                      <button
                        type="button"
                        disabled={busy}
                        onClick={() => void handleRequestExecute(folder)}
                        className="inline-flex items-center gap-1.5 rounded-lg border border-sky-200 dark:border-sky-900 bg-sky-50 dark:bg-sky-950/60 px-3 py-1.5 text-xs font-medium text-sky-700 dark:text-sky-300 hover:bg-sky-100 dark:hover:bg-sky-900/60 disabled:opacity-50 transition-colors"
                      >
                        <Play className="h-3.5 w-3.5" />
                        <span>Ejecutar</span>
                      </button>

                      <button
                        type="button"
                        disabled={busy}
                        onClick={() => setRemoveTarget(folder)}
                        className="inline-flex items-center gap-1.5 rounded-lg border border-rose-200 dark:border-rose-900/70 bg-white dark:bg-zinc-900 px-3 py-1.5 text-xs font-medium text-rose-600 dark:text-rose-400 hover:bg-rose-50 dark:hover:bg-rose-950/50 disabled:opacity-50 transition-colors"
                      >
                        <Trash2 className="h-3.5 w-3.5" />
                        <span>Quitar</span>
                      </button>
                    </div>
                  </div>
                </div>

                {isExpanded ? (
                  <div className="border-t border-slate-200/80 dark:border-zinc-800 bg-slate-50/75 dark:bg-zinc-950/50 p-4 space-y-5">
                    <div className="space-y-3">
                      <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-2">
                        <div>
                          <h3 className="text-xs font-semibold uppercase tracking-wide text-slate-700 dark:text-zinc-300">
                            Modo de organización para esta carpeta
                          </h3>
                          <p className="text-xs text-slate-500 dark:text-zinc-400">
                            Hereda la estrategia global o sobreescríbela solo para &quot;{folder.name}&quot;.
                          </p>
                        </div>

                        <select
                          aria-label={`Modo local para ${folder.name}`}
                          disabled={busy}
                          value={localOverride ? localOverride.mode : "inherit"}
                          onChange={(event) =>
                            handleChangeLocalMode(folder, event.target.value)
                          }
                          className="rounded-lg border border-slate-200 dark:border-zinc-700 bg-white dark:bg-zinc-900 px-3 py-1.5 text-xs font-medium text-slate-800 dark:text-zinc-200"
                        >
                          <option value="inherit">
                            Heredar ajuste global ({translateOrganizationMode(config.organization.mode)})
                          </option>
                          <option value="manual_rules">Solo reglas manuales</option>
                          <option value="by_category">Por categorías inteligentes</option>
                          <option value="by_date">Por fechas</option>
                          <option value="by_topic_cluster">Agrupación por tema</option>
                          <option value="ai_organized">Organización con IA</option>
                          <option value="combined">Modo combinado</option>
                        </select>
                      </div>

                      {folderUsesAi && !config.ai.enabled ? (
                        <div className="rounded-lg border border-amber-200 dark:border-amber-900 bg-amber-50/80 dark:bg-amber-950/50 px-3 py-2 text-xs text-amber-900 dark:text-amber-200">
                          Esta carpeta usa IA, pero el Modo IA está desactivado en Ajustes → Modo IA.
                        </div>
                      ) : null}

                      {localOverride ? (
                        <div className="grid grid-cols-1 md:grid-cols-3 gap-3 rounded-lg border border-slate-200/80 dark:border-zinc-800 bg-white dark:bg-zinc-900 p-3">
                          {localOverride.mode === "combined" ? (
                            <label className="block space-y-1 text-xs">
                              <span className="font-medium text-slate-700 dark:text-zinc-300">
                                Flujo combinado
                              </span>
                              <select
                                disabled={busy}
                                value={
                                  localOverride.combined_pipeline ??
                                  config.organization.combined_pipeline
                                }
                                onChange={(event) =>
                                  handlePatchLocalOverride(folder, {
                                    combined_pipeline: event.target
                                      .value as CombinedPipeline,
                                  })
                                }
                                className="w-full rounded-lg border border-slate-200 dark:border-zinc-700 bg-slate-50 dark:bg-zinc-950 px-2.5 py-1.5 text-xs text-slate-800 dark:text-zinc-200"
                              >
                                {(
                                  [
                                    "manual_then_category",
                                    "manual_then_date",
                                    "manual_then_topic",
                                    "manual_then_ai",
                                    "category_then_date",
                                    "topic_then_date",
                                    "manual_then_category_date",
                                    "manual_then_topic_date",
                                  ] as CombinedPipeline[]
                                ).map((p) => (
                                  <option key={p} value={p}>
                                    {translateCombinedPipeline(p)}
                                  </option>
                                ))}
                              </select>
                            </label>
                          ) : null}

                          {showDateFields ? (
                            <>
                              <label className="block space-y-1 text-xs">
                                <span className="font-medium text-slate-700 dark:text-zinc-300">
                                  Formato de subcarpetas de fecha
                                </span>
                                <select
                                  disabled={busy}
                                  value={
                                    localOverride.date_format ??
                                    config.organization.date_format
                                  }
                                  onChange={(event) =>
                                    handlePatchLocalOverride(folder, {
                                      date_format: event.target
                                        .value as DateFormatOption,
                                    })
                                  }
                                  className="w-full rounded-lg border border-slate-200 dark:border-zinc-700 bg-slate-50 dark:bg-zinc-950 px-2.5 py-1.5 text-xs text-slate-800 dark:text-zinc-200"
                                >
                                  {(
                                    [
                                      "YYYY",
                                      "YYYY-MM",
                                      "YYYY/MM",
                                      "YYYY/MM/DD",
                                    ] as DateFormatOption[]
                                  ).map((fmt) => (
                                    <option key={fmt} value={fmt}>
                                      {translateDateFormat(fmt)}
                                    </option>
                                  ))}
                                </select>
                              </label>

                              <label className="block space-y-1 text-xs">
                                <span className="font-medium text-slate-700 dark:text-zinc-300">
                                  Criterio temporal
                                </span>
                                <select
                                  disabled={busy}
                                  value={
                                    localOverride.date_criterion ??
                                    config.organization.date_criterion
                                  }
                                  onChange={(event) =>
                                    handlePatchLocalOverride(folder, {
                                      date_criterion: event.target
                                        .value as DateCriterion,
                                    })
                                  }
                                  className="w-full rounded-lg border border-slate-200 dark:border-zinc-700 bg-slate-50 dark:bg-zinc-950 px-2.5 py-1.5 text-xs text-slate-800 dark:text-zinc-200"
                                >
                                  {(["modified", "created"] as DateCriterion[]).map(
                                    (crit) => (
                                      <option key={crit} value={crit}>
                                        {translateDateCriterion(crit)}
                                      </option>
                                    )
                                  )}
                                </select>
                              </label>
                            </>
                          ) : null}

                          {showTopicFields ? (
                            <>
                              <label className="block space-y-1 text-xs">
                                <span className="font-medium text-slate-700 dark:text-zinc-300">
                                  Mínimo de documentos por tema
                                </span>
                                <input
                                  type="number"
                                  min={2}
                                  max={10}
                                  disabled={busy}
                                  value={
                                    localOverride.min_topic_group_size ??
                                    config.organization.min_topic_group_size
                                  }
                                  onChange={(event) => {
                                    const n = Number(event.target.value);
                                    if (Number.isInteger(n) && n >= 2 && n <= 10) {
                                      handlePatchLocalOverride(folder, {
                                        min_topic_group_size: n,
                                      });
                                    }
                                  }}
                                  className="w-full rounded-lg border border-slate-200 dark:border-zinc-700 bg-slate-50 dark:bg-zinc-950 px-2.5 py-1.5 text-xs text-slate-800 dark:text-zinc-200"
                                />
                              </label>

                              <label className="block space-y-1 text-xs">
                                <span className="font-medium text-slate-700 dark:text-zinc-300">
                                  Respaldo sin coincidencia de tema
                                </span>
                                <select
                                  disabled={busy}
                                  value={
                                    localOverride.topic_fallback ??
                                    config.organization.topic_fallback
                                  }
                                  onChange={(event) =>
                                    handlePatchLocalOverride(folder, {
                                      topic_fallback: event.target
                                        .value as TopicFallbackStrategy,
                                    })
                                  }
                                  className="w-full rounded-lg border border-slate-200 dark:border-zinc-700 bg-slate-50 dark:bg-zinc-950 px-2.5 py-1.5 text-xs text-slate-800 dark:text-zinc-200"
                                >
                                  {(
                                    [
                                      "leave_untouched",
                                      "fallback_category",
                                      "fallback_date",
                                    ] as TopicFallbackStrategy[]
                                  ).map((fb) => (
                                    <option key={fb} value={fb}>
                                      {translateTopicFallback(fb)}
                                    </option>
                                  ))}
                                </select>
                              </label>
                            </>
                          ) : null}
                        </div>
                      ) : null}
                    </div>

                    <div className="space-y-3">
                      <div className="flex flex-col md:flex-row md:items-center justify-between gap-2">
                        <div>
                          <h3 className="text-xs font-semibold uppercase tracking-wide text-slate-700 dark:text-zinc-300">
                            Exclusiones de la carpeta ({folder.exclusions.length})
                          </h3>
                          <p className="text-xs text-slate-500 dark:text-zinc-400">
                            Los archivos, subcarpetas o globs excluidos jamás serán leídos, simulados ni movidos.
                          </p>
                        </div>

                        <div className="flex flex-wrap items-center gap-2">
                          <button
                            type="button"
                            disabled={busy}
                            onClick={() => void handleAddFileExclusion(folder)}
                            className="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 dark:border-zinc-700 bg-white dark:bg-zinc-800 px-3 py-1.5 text-xs font-medium text-slate-700 dark:text-zinc-200 hover:bg-slate-100 dark:hover:bg-zinc-700 disabled:opacity-50 transition-colors"
                          >
                            <FileX className="h-3.5 w-3.5 text-amber-600 dark:text-amber-400" />
                            <span>Excluir archivo</span>
                          </button>

                          <button
                            type="button"
                            disabled={busy}
                            onClick={() => void handleAddDirectoryExclusion(folder)}
                            className="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 dark:border-zinc-700 bg-white dark:bg-zinc-800 px-3 py-1.5 text-xs font-medium text-slate-700 dark:text-zinc-200 hover:bg-slate-100 dark:hover:bg-zinc-700 disabled:opacity-50 transition-colors"
                          >
                            <FolderX className="h-3.5 w-3.5 text-violet-600 dark:text-violet-400" />
                            <span>Excluir subcarpeta</span>
                          </button>
                        </div>
                      </div>

                      <div className="flex flex-wrap items-center gap-2">
                        <input
                          type="text"
                          value={globInputs[folder.id] ?? ""}
                          onChange={(event) =>
                            setGlobInputs((prev) => ({
                              ...prev,
                              [folder.id]: event.target.value,
                            }))
                          }
                          onKeyDown={(event) => {
                            if (event.key === "Enter") {
                              event.preventDefault();
                              void handleAddGlobExclusion(folder.id);
                            }
                          }}
                          placeholder="Patrón glob (ej. *.bak, borrador_*, privado/**)"
                          className="flex-1 min-w-56 rounded-lg border border-slate-200 dark:border-zinc-700 bg-white dark:bg-zinc-900 px-3 py-1.5 text-xs font-mono text-slate-900 dark:text-zinc-100"
                        />
                        <button
                          type="button"
                          disabled={busy}
                          onClick={() => void handleAddGlobExclusion(folder.id)}
                          className="inline-flex items-center gap-1.5 rounded-lg bg-slate-800 hover:bg-slate-900 dark:bg-zinc-700 dark:hover:bg-zinc-600 px-3 py-1.5 text-xs font-medium text-white disabled:opacity-50 transition-colors"
                        >
                          <Plus className="h-3.5 w-3.5" />
                          <span>Agregar glob</span>
                        </button>
                      </div>

                      {folder.exclusions.length === 0 ? (
                        <p className="text-xs text-slate-500 dark:text-zinc-400 italic">
                          Sin exclusiones específicas en esta carpeta.
                        </p>
                      ) : (
                        <div className="flex flex-wrap gap-2">
                          {folder.exclusions.map((excl) => (
                            <div
                              key={excl.id}
                              className="inline-flex items-center gap-2 rounded-lg border border-slate-200 dark:border-zinc-700 bg-white dark:bg-zinc-900 px-2.5 py-1.5 text-xs shadow-2xs"
                            >
                              <ExclusionKindBadge kind={excl.kind} />
                              <span className="font-mono text-slate-800 dark:text-zinc-200 break-all max-w-md">
                                {excl.pattern}
                              </span>
                              <button
                                type="button"
                                disabled={busy}
                                onClick={() =>
                                  void handleRemoveExclusion(folder.id, excl.id)
                                }
                                title="Eliminar exclusión"
                                className="rounded p-0.5 text-slate-400 hover:text-rose-600 dark:hover:text-rose-400 transition-colors"
                              >
                                <X className="h-3.5 w-3.5" />
                              </button>
                            </div>
                          ))}
                        </div>
                      )}
                    </div>
                  </div>
                ) : null}
              </div>
            );
          })}
        </div>
      )}

      <ConfirmDialog
        open={executeTarget !== null}
        title="Confirmar ejecución inmediata"
        description={
          executeTarget
            ? `Se evaluarán y aplicarán las reglas y estrategia configuradas sobre "${executeTarget.name}" (${executeTarget.path}). Todas las acciones reversibles quedarán registradas en history.db.`
            : ""
        }
        confirmLabel="Ejecutar ahora"
        busy={busy}
        onConfirm={() => void handleConfirmExecute()}
        onCancel={() => setExecuteTarget(null)}
      />

      <ConfirmDialog
        open={removeTarget !== null}
        title="Quitar carpeta vigilada"
        description={
          removeTarget
            ? `Dejarás de vigilar "${removeTarget.name}". Las reglas vinculadas exclusivamente a esta carpeta se desactivarán automáticamente para evitar movimientos inesperados.`
            : ""
        }
        confirmLabel="Quitar carpeta"
        destructive
        busy={busy}
        onConfirm={() => void handleConfirmRemove()}
        onCancel={() => setRemoveTarget(null)}
      />
    </div>
  );
}
