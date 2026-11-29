import { useEffect, useMemo, useState } from "react";
import {
  ArrowRight,
  ChevronDown,
  ChevronRight,
  FlaskConical,
  Loader2,
  Play,
  ShieldBan,
  ShieldCheck,
  Sparkles,
} from "lucide-react";
import { keplerApi, normalizeIpcError } from "../api/kepler";
import { ActionBadge, StrategyBadge } from "../components/Badges";
import { ConfirmDialog } from "../components/ConfirmDialog";
import type { DryRunReport, RulesConfig } from "../types/ipc";
import {
  basenameFromPath,
  formatBytes,
  translateAiPipelineMode,
  translateAiProviderKind,
  translateOrganizationMode,
  translateSkipReason,
} from "../utils/format";

interface SimulatorViewProps {
  config: RulesConfig;
  initialFolderId: string | null;
  autoRunToken: number;
  onNotifyError: (code: string, message: string) => void;
  onExecuteFoldersNow: (folderIds: string[]) => Promise<void>;
}

export function SimulatorView({
  config,
  initialFolderId,
  autoRunToken,
  onNotifyError,
  onExecuteFoldersNow,
}: SimulatorViewProps) {
  const [selectedFolderId, setSelectedFolderId] = useState<string>(
    initialFolderId ?? ""
  );
  const [reports, setReports] = useState<DryRunReport[]>([]);
  const [running, setRunning] = useState(false);
  const [applying, setApplying] = useState(false);
  const [showSkipped, setShowSkipped] = useState(false);
  const [confirmApplyOpen, setConfirmApplyOpen] = useState(false);

  const runSimulation = async (folderId: string) => {
    setRunning(true);
    try {
      const target = folderId.length > 0 ? folderId : null;
      const result = await keplerApi.runDryRun(target);
      setReports(result);
    } catch (err) {
      const ipc = normalizeIpcError(err);
      onNotifyError(ipc.code, ipc.message);
    } finally {
      setRunning(false);
    }
  };

  useEffect(() => {
    if (initialFolderId !== null) {
      setSelectedFolderId(initialFolderId);
    }
  }, [initialFolderId]);

  useEffect(() => {
    if (config.watched_folders.length === 0) {
      setReports([]);
      return;
    }
    const folderToRun = initialFolderId ?? selectedFolderId;
    void runSimulation(folderToRun);
  }, [autoRunToken]);

  const usesAiInSelection = useMemo(() => {
    const foldersToCheck =
      selectedFolderId.length > 0
        ? config.watched_folders.filter((f) => f.id === selectedFolderId)
        : config.watched_folders.filter((f) => f.enabled);

    return foldersToCheck.some((folder) => {
      const mode = folder.organization_override?.mode ?? config.organization.mode;
      const pipe =
        folder.organization_override?.combined_pipeline ??
        config.organization.combined_pipeline;
      return (
        mode === "ai_organized" ||
        (mode === "combined" && pipe === "manual_then_ai")
      );
    });
  }, [config, selectedFolderId]);

  const totals = useMemo(() => {
    let scanned = 0;
    let planned = 0;
    let skipped = 0;
    let excluded = 0;
    let blocked = 0;
    let noMatch = 0;
    let collisions = 0;
    for (const report of reports) {
      scanned += report.scanned_files;
      planned += report.planned_actions.length;
      skipped += report.skipped_files.length;
      excluded += report.skipped_files.filter(
        (s) => s.reason.reason === "excluded"
      ).length;
      blocked += report.skipped_files.filter(
        (s) => s.reason.reason === "blocked_destination"
      ).length;
      noMatch += report.skipped_files.filter(
        (s) => s.reason.reason === "no_matching_rule"
      ).length;
      collisions += report.planned_actions.filter(
        (a) => a.collision_resolved
      ).length;
    }
    return { scanned, planned, skipped, excluded, blocked, noMatch, collisions };
  }, [reports]);

  const applyPlannedReports = async () => {
    const folderIds = reports
      .filter((r) => r.planned_actions.length > 0)
      .map((r) => r.folder_id);
    if (folderIds.length === 0) {
      setConfirmApplyOpen(false);
      return;
    }
    setApplying(true);
    try {
      await onExecuteFoldersNow(folderIds);
      setConfirmApplyOpen(false);
      await runSimulation(selectedFolderId);
    } finally {
      setApplying(false);
    }
  };

  const handleClickApply = () => {
    if (!config.confirm_before_apply) {
      void applyPlannedReports();
      return;
    }
    setConfirmApplyOpen(true);
  };

  return (
    <div className="space-y-6">
      <div className="flex flex-col sm:flex-row sm:items-center sm:justify-between gap-4">
        <div>
          <h1 className="text-2xl font-semibold tracking-tight text-slate-900 dark:text-zinc-100">
            Simulador (Dry-Run)
          </h1>
          <p className="mt-1 text-sm text-slate-600 dark:text-zinc-400">
            Previsualiza el cambio exacto Antes → Después con motivos, exclusiones y control anti-colisiones.
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-2.5">
          <select
            value={selectedFolderId}
            onChange={(event) => setSelectedFolderId(event.target.value)}
            aria-label="Seleccionar carpeta a simular"
            className="rounded-lg border border-slate-200 dark:border-zinc-700 bg-white dark:bg-zinc-900 px-3 py-2 text-sm text-slate-800 dark:text-zinc-200"
          >
            <option value="">Todas las carpetas activas</option>
            {config.watched_folders.map((folder) => (
              <option key={folder.id} value={folder.id}>
                {folder.name} ({folder.path})
              </option>
            ))}
          </select>

          <button
            type="button"
            disabled={running || config.watched_folders.length === 0}
            onClick={() => void runSimulation(selectedFolderId)}
            className="inline-flex items-center gap-2 rounded-lg bg-sky-600 hover:bg-sky-700 dark:bg-sky-600 dark:hover:bg-sky-500 px-4 py-2 text-sm font-medium text-white shadow-xs disabled:opacity-50 transition-colors"
          >
            {running && usesAiInSelection ? (
              <Loader2 className="h-4 w-4 animate-spin" />
            ) : (
              <FlaskConical className="h-4 w-4" />
            )}
            <span>
              {running
                ? usesAiInSelection
                  ? "Analizando con IA..."
                  : "Simulando..."
                : "Ejecutar simulación"}
            </span>
          </button>

          <button
            type="button"
            disabled={running || applying || totals.planned === 0}
            onClick={handleClickApply}
            className="inline-flex items-center gap-2 rounded-lg border border-slate-200 dark:border-zinc-700 bg-white dark:bg-zinc-900 px-3.5 py-2 text-sm font-medium text-slate-700 dark:text-zinc-200 hover:bg-slate-50 dark:hover:bg-zinc-800 disabled:opacity-40 transition-colors"
          >
            <Play className="h-4 w-4 text-emerald-600 dark:text-emerald-400" />
            <span>
              {applying ? "Aplicando..." : "Aplicar cambios reales ahora"}
            </span>
          </button>
        </div>
      </div>

      {running && usesAiInSelection ? (
        <div
          role="status"
          className="flex items-center gap-3 rounded-xl border border-fuchsia-200 dark:border-fuchsia-900/70 bg-fuchsia-50/85 dark:bg-fuchsia-950/45 p-4 text-xs text-fuchsia-950 dark:text-fuchsia-200"
        >
          <Loader2 className="h-4 w-4 shrink-0 animate-spin text-fuchsia-600 dark:text-fuchsia-400" />
          <div className="space-y-0.5">
            <p className="font-semibold">Analizando documentos con IA...</p>
            <p className="text-[11px] opacity-90">
              {translateAiProviderKind(config.ai.primary_provider.provider_kind)} ({config.ai.primary_provider.model}) ·{" "}
              {translateAiPipelineMode(config.ai.pipeline_mode)} · Límite de {config.ai.max_files_per_batch} archivos por lote (exclusiones filtradas antes de enviar).
            </p>
          </div>
        </div>
      ) : null}

      <div className="flex items-start gap-3 rounded-xl border border-sky-200 dark:border-sky-900/70 bg-sky-50/80 dark:bg-sky-950/40 p-3.5 text-xs text-sky-900 dark:text-sky-200">
        <ShieldCheck className="h-4 w-4 shrink-0 mt-0.5 text-sky-600 dark:text-sky-400" />
        <p className="leading-relaxed">
          <strong>Modo de solo lectura:</strong> evalúa reglas manuales, modo{" "}
          <strong>{translateOrganizationMode(config.organization.mode)}</strong>
          {config.organization.enable_content_scan ||
          (usesAiInSelection && config.ai.send_document_content)
            ? " y lectura interna de documentos (.txt, .md, .docx, .pdf)"
            : ""}
          , sin modificar archivos reales en disco.
        </p>
      </div>

      <div className="grid grid-cols-2 sm:grid-cols-4 gap-3">
        <div className="rounded-xl border border-slate-200/90 dark:border-zinc-800 bg-white dark:bg-zinc-900 p-3.5 shadow-2xs">
          <p className="text-xs text-slate-500 dark:text-zinc-400">Escaneados</p>
          <p className="mt-1 text-lg font-semibold text-slate-900 dark:text-zinc-100 tabular-nums">
            {totals.scanned}
          </p>
        </div>
        <div className="rounded-xl border border-slate-200/90 dark:border-zinc-800 bg-white dark:bg-zinc-900 p-3.5 shadow-2xs">
          <p className="text-xs text-slate-500 dark:text-zinc-400">
            Acciones planificadas
          </p>
          <p className="mt-1 text-lg font-semibold text-sky-600 dark:text-sky-400 tabular-nums">
            {totals.planned}
          </p>
        </div>
        <div className="rounded-xl border border-slate-200/90 dark:border-zinc-800 bg-white dark:bg-zinc-900 p-3.5 shadow-2xs">
          <p className="text-xs text-slate-500 dark:text-zinc-400">
            Colisiones resueltas
          </p>
          <p className="mt-1 text-lg font-semibold text-amber-600 dark:text-amber-400 tabular-nums">
            {totals.collisions}
          </p>
        </div>
        <div className="rounded-xl border border-slate-200/90 dark:border-zinc-800 bg-white dark:bg-zinc-900 p-3.5 shadow-2xs">
          <p className="text-xs text-slate-500 dark:text-zinc-400">
            Omitidos ({totals.excluded} excluidos)
          </p>
          <p className="mt-1 text-lg font-semibold text-slate-700 dark:text-zinc-300 tabular-nums">
            {totals.skipped}
          </p>
        </div>
      </div>

      <section className="rounded-xl border border-slate-200/90 dark:border-zinc-800 bg-white dark:bg-zinc-900 shadow-xs overflow-hidden">
        <div className="px-5 py-3.5 border-b border-slate-200/80 dark:border-zinc-800 flex items-center justify-between">
          <h2 className="text-sm font-semibold text-slate-900 dark:text-zinc-100">
            Comparativa Antes → Después ({totals.planned})
          </h2>
          {totals.planned > 0 ? (
            <span className="text-xs text-slate-500 dark:text-zinc-400">
              Verifica el motivo exacto antes de aplicar cambios
            </span>
          ) : null}
        </div>

        {totals.planned === 0 ? (
          <div className="p-8 text-center text-sm text-slate-500 dark:text-zinc-400">
            {config.watched_folders.length === 0
              ? "Agrega al menos una carpeta vigilada para simular."
              : "Ningún archivo requiere organización en la simulación actual."}
          </div>
        ) : (
          <div className="divide-y divide-slate-200/70 dark:divide-zinc-800">
            {reports.flatMap((report) =>
              report.planned_actions.map((action, idx) => {
                const reasonBadge =
                  action.reason_label && action.reason_label.trim().length > 0
                    ? action.reason_label
                    : action.rule_name;
                const isAiAction =
                  action.rule_id.startsWith("ai:") ||
                  reasonBadge.startsWith("IA:");

                return (
                  <div
                    key={`${report.folder_id}-${action.rule_id}-${idx}`}
                    className="p-4 space-y-3 hover:bg-slate-50/70 dark:hover:bg-zinc-800/35 transition-colors"
                  >
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <div className="flex flex-wrap items-center gap-2">
                        <ActionBadge kind={action.action_kind} />
                        <StrategyBadge label={reasonBadge} />
                        <span className="text-sm font-semibold text-slate-900 dark:text-zinc-100">
                          {basenameFromPath(action.source_path)}
                        </span>
                        <span className="text-xs text-slate-500 dark:text-zinc-400 tabular-nums">
                          {formatBytes(action.file_size)}
                        </span>
                      </div>

                      {action.collision_resolved ? (
                        <span className="inline-flex items-center gap-1 rounded-md border border-amber-200 dark:border-amber-900 bg-amber-50 dark:bg-amber-950/60 px-2 py-0.5 text-[11px] font-medium text-amber-700 dark:text-amber-300">
                          <Sparkles className="h-3 w-3" />
                          <span>Sufijo anti-colisión</span>
                        </span>
                      ) : (
                        <span className="text-[11px] font-medium text-emerald-700 dark:text-emerald-400">
                          Sin colisión
                        </span>
                      )}
                    </div>

                    {isAiAction ? (
                      <div className="rounded-lg border border-fuchsia-200/80 dark:border-fuchsia-900/60 bg-fuchsia-50/60 dark:bg-fuchsia-950/30 px-3 py-1.5 text-xs text-fuchsia-900 dark:text-fuchsia-200">
                        <strong className="font-semibold">Motivo de la IA:</strong>{" "}
                        {reasonBadge.replace(/^IA:\s*/, "")}
                      </div>
                    ) : null}

                    <div className="grid grid-cols-1 lg:grid-cols-[1fr_auto_1fr] items-stretch gap-2.5">
                      <div className="rounded-lg border border-slate-200/80 dark:border-zinc-800 bg-slate-50 dark:bg-zinc-950/60 px-3 py-2">
                        <p className="text-[10px] font-semibold uppercase tracking-wide text-slate-500 dark:text-zinc-400">
                          Antes (Origen)
                        </p>
                        <p className="mt-1 font-mono text-[11px] text-slate-700 dark:text-zinc-300 break-all">
                          {action.source_path}
                        </p>
                      </div>

                      <div className="hidden lg:flex items-center justify-center px-1 text-slate-400">
                        <ArrowRight className="h-4 w-4" />
                      </div>

                      <div className="rounded-lg border border-sky-200/80 dark:border-sky-900/70 bg-sky-50/50 dark:bg-sky-950/30 px-3 py-2">
                        <p className="text-[10px] font-semibold uppercase tracking-wide text-sky-700 dark:text-sky-400">
                          Después (Destino)
                        </p>
                        <p className="mt-1 font-mono text-[11px] text-sky-900 dark:text-sky-200 break-all">
                          {action.destination_path ??
                            "Papelera de Reciclaje de Windows"}
                        </p>
                      </div>
                    </div>
                  </div>
                );
              })
            )}
          </div>
        )}
      </section>

      {totals.skipped > 0 ? (
        <section className="rounded-xl border border-slate-200/90 dark:border-zinc-800 bg-white dark:bg-zinc-900 shadow-xs overflow-hidden">
          <button
            type="button"
            onClick={() => setShowSkipped((prev) => !prev)}
            className="w-full flex items-center justify-between px-4 py-3 text-left text-sm font-semibold text-slate-900 dark:text-zinc-100 hover:bg-slate-50 dark:hover:bg-zinc-800/40 transition-colors"
          >
            <span>
              Elementos omitidos ({totals.skipped}
              {totals.excluded > 0 ? ` · ${totals.excluded} excluidos` : ""}
              {totals.blocked > 0 ? ` · ${totals.blocked} bloqueados` : ""}
              {usesAiInSelection && totals.noMatch > 0
                ? ` · ${totals.noMatch} fuera de lote / sin propuesta (máx. ${config.ai.max_files_per_batch}/lote)`
                : ""}
              )
            </span>
            {showSkipped ? (
              <ChevronDown className="h-4 w-4 text-slate-500" />
            ) : (
              <ChevronRight className="h-4 w-4 text-slate-500" />
            )}
          </button>

          {showSkipped ? (
            <div className="border-t border-slate-200/80 dark:border-zinc-800 divide-y divide-slate-200/70 dark:divide-zinc-800 max-h-80 overflow-y-auto">
              {reports.flatMap((report) =>
                report.skipped_files.map((item, idx) => {
                  const isExcluded = item.reason.reason === "excluded";
                  return (
                    <div
                      key={`${report.folder_id}-skip-${idx}`}
                      className="px-4 py-2.5 flex flex-col sm:flex-row sm:items-center justify-between gap-2 text-xs"
                    >
                      <span className="font-mono text-slate-700 dark:text-zinc-300 break-all">
                        {item.path}
                      </span>
                      {isExcluded ? (
                        <span className="inline-flex items-center gap-1 rounded-md border border-amber-200 dark:border-amber-900 bg-amber-50 dark:bg-amber-950/60 px-2 py-0.5 text-[11px] font-medium text-amber-700 dark:text-amber-300 shrink-0">
                          <ShieldBan className="h-3 w-3" />
                          <span>{translateSkipReason(item.reason)}</span>
                        </span>
                      ) : (
                        <span className="text-slate-500 dark:text-zinc-400 shrink-0">
                          {translateSkipReason(item.reason)}
                        </span>
                      )}
                    </div>
                  );
                })
              )}
            </div>
          ) : null}
        </section>
      ) : null}

      <ConfirmDialog
        open={confirmApplyOpen}
        title="Aplicar cambios reales ahora"
        description={`Se ejecutarán ${totals.planned} acciones planificadas sobre las carpetas simuladas y se registrarán en history.db.`}
        confirmLabel="Aplicar cambios ahora"
        busy={applying}
        onConfirm={() => void applyPlannedReports()}
        onCancel={() => setConfirmApplyOpen(false)}
      />
    </div>
  );
}
