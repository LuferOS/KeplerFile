import {
  Activity,
  ArrowRight,
  BrainCircuit,
  FlaskConical,
  FolderCheck,
  FolderOpen,
  ListChecks,
  Pause,
  Play,
  RotateCcw,
  SlidersHorizontal,
} from "lucide-react";
import { ActionBadge, StatusBadge, StrategyBadge } from "../components/Badges";
import type { AppStatusDto, HistoryEntry, RulesConfig } from "../types/ipc";
import {
  basenameFromPath,
  formatBytes,
  formatUnixTimestamp,
  translateAiPipelineMode,
  translateAiProviderKind,
  translateCombinedPipeline,
  translateOrganizationMode,
} from "../utils/format";

interface DashboardViewProps {
  status: AppStatusDto | null;
  config: RulesConfig;
  recentHistory: HistoryEntry[];
  busyPause: boolean;
  undoingId: string | null;
  onTogglePause: () => void;
  onOpenSimulator: () => void;
  onOpenHistory: () => void;
  onOpenSettings: () => void;
  onUndoEntry: (entryId: string) => void;
  onRevealInExplorer: (path: string) => void;
}

export function DashboardView({
  status,
  config,
  recentHistory,
  busyPause,
  undoingId,
  onTogglePause,
  onOpenSimulator,
  onOpenHistory,
  onOpenSettings,
  onUndoEntry,
  onRevealInExplorer,
}: DashboardViewProps) {
  const paused = status?.global_paused ?? config.global_paused;
  const activeFolders = config.watched_folders.filter((f) => f.enabled).length;
  const activeRules = config.rules.filter((r) => r.enabled).length;
  const lastFive = recentHistory.slice(0, 5);
  const org = config.organization;
  const usesAiGlobal =
    org.mode === "ai_organized" ||
    (org.mode === "combined" && org.combined_pipeline === "manual_then_ai");

  return (
    <div className="space-y-6">
      <div className="flex flex-col sm:flex-row sm:items-center sm:justify-between gap-4 pb-1">
        <div>
          <h1 className="text-2xl font-semibold tracking-tight text-slate-900 dark:text-zinc-100">
            Panel de control
          </h1>
          <p className="mt-1 text-sm text-slate-600 dark:text-zinc-400">
            Supervisión en tiempo real, modo de organización inteligente y movimientos recientes.
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-2.5">
          <button
            type="button"
            disabled={busyPause}
            onClick={onTogglePause}
            className={`inline-flex items-center gap-2 rounded-lg px-4 py-2 text-sm font-medium text-white shadow-xs transition-colors disabled:opacity-50 ${
              paused
                ? "bg-sky-600 hover:bg-sky-700 dark:bg-sky-600 dark:hover:bg-sky-500"
                : "bg-slate-800 hover:bg-slate-900 dark:bg-zinc-700 dark:hover:bg-zinc-600"
            }`}
          >
            {paused ? (
              <Play className="h-4 w-4" />
            ) : (
              <Pause className="h-4 w-4" />
            )}
            <span>{paused ? "Reanudar vigilancia" : "Pausar vigilancia"}</span>
          </button>

          <button
            type="button"
            onClick={onOpenSimulator}
            className="inline-flex items-center gap-2 rounded-lg border border-slate-200 dark:border-zinc-700 bg-white dark:bg-zinc-900 px-4 py-2 text-sm font-medium text-slate-700 dark:text-zinc-200 shadow-2xs hover:bg-slate-50 dark:hover:bg-zinc-800 transition-colors"
          >
            <FlaskConical className="h-4 w-4 text-sky-600 dark:text-sky-400" />
            <span>Simulación rápida</span>
          </button>
        </div>
      </div>

      <div className="grid grid-cols-1 sm:grid-cols-2 xl:grid-cols-4 gap-4">
        <div className="rounded-xl border border-slate-200/90 dark:border-zinc-800 bg-white dark:bg-zinc-900 p-4 shadow-xs">
          <div className="flex items-center justify-between">
            <span className="text-xs font-medium uppercase tracking-wide text-slate-500 dark:text-zinc-400">
              Estado del motor
            </span>
            <Activity
              className={`h-4 w-4 ${
                paused
                  ? "text-amber-500"
                  : "text-emerald-600 dark:text-emerald-400"
              }`}
            />
          </div>
          <p className="mt-2.5 text-lg font-semibold text-slate-900 dark:text-zinc-100">
            {paused ? "En pausa" : "Vigilancia activa"}
          </p>
          <p className="mt-1 text-xs text-slate-500 dark:text-zinc-400">
            {status
              ? `Anti-rebote: ${config.debounce_ms} ms · Recuperaciones: ${status.overflow_recoveries}`
              : "Conectado al motor local"}
          </p>
        </div>

        <div className="rounded-xl border border-slate-200/90 dark:border-zinc-800 bg-white dark:bg-zinc-900 p-4 shadow-xs">
          <div className="flex items-center justify-between">
            <span className="text-xs font-medium uppercase tracking-wide text-slate-500 dark:text-zinc-400">
              Carpetas activas
            </span>
            <FolderCheck className="h-4 w-4 text-sky-600 dark:text-sky-400" />
          </div>
          <p className="mt-2.5 text-lg font-semibold text-slate-900 dark:text-zinc-100 tabular-nums">
            {activeFolders}{" "}
            <span className="text-sm font-normal text-slate-500 dark:text-zinc-400">
              / {config.watched_folders.length}
            </span>
          </p>
          <p className="mt-1 text-xs text-slate-500 dark:text-zinc-400">
            Rutas críticas protegidas
          </p>
        </div>

        <div className="rounded-xl border border-slate-200/90 dark:border-zinc-800 bg-white dark:bg-zinc-900 p-4 shadow-xs">
          <div className="flex items-center justify-between">
            <span className="text-xs font-medium uppercase tracking-wide text-slate-500 dark:text-zinc-400">
              Reglas manuales
            </span>
            <ListChecks className="h-4 w-4 text-indigo-600 dark:text-indigo-400" />
          </div>
          <p className="mt-2.5 text-lg font-semibold text-slate-900 dark:text-zinc-100 tabular-nums">
            {activeRules}{" "}
            <span className="text-sm font-normal text-slate-500 dark:text-zinc-400">
              / {config.rules.length}
            </span>
          </p>
          <p className="mt-1 text-xs text-slate-500 dark:text-zinc-400">
            Validación determinista sin ciclos
          </p>
        </div>

        <div className="rounded-xl border border-slate-200/90 dark:border-zinc-800 bg-white dark:bg-zinc-900 p-4 shadow-xs">
          <div className="flex items-center justify-between">
            <span className="text-xs font-medium uppercase tracking-wide text-slate-500 dark:text-zinc-400">
              Historial reciente
            </span>
            <RotateCcw className="h-4 w-4 text-teal-600 dark:text-teal-400" />
          </div>
          <p className="mt-2.5 text-lg font-semibold text-slate-900 dark:text-zinc-100 tabular-nums">
            {recentHistory.length}
          </p>
          <p className="mt-1 text-xs text-slate-500 dark:text-zinc-400">
            Diario transaccional en SQLite v2
          </p>
        </div>
      </div>

      <section className="rounded-xl border border-slate-200/90 dark:border-zinc-800 bg-white dark:bg-zinc-900 p-4 shadow-xs flex flex-col md:flex-row md:items-center justify-between gap-4">
        <div className="flex items-start gap-3">
          <div className="rounded-lg bg-sky-50 dark:bg-sky-950/60 border border-sky-200/70 dark:border-sky-900 p-2.5 text-sky-600 dark:text-sky-400 shrink-0">
            <BrainCircuit className="h-5 w-5" />
          </div>
          <div className="space-y-1">
            <div className="flex flex-wrap items-center gap-2">
              <h2 className="text-sm font-semibold text-slate-900 dark:text-zinc-100">
                Modo de organización global:{" "}
                <span className="text-sky-700 dark:text-sky-300">
                  {translateOrganizationMode(org.mode)}
                </span>
              </h2>
              {org.mode === "combined" ? (
                <span className="rounded-md bg-slate-100 dark:bg-zinc-800 px-2 py-0.5 text-[11px] font-medium text-slate-700 dark:text-zinc-300">
                  {translateCombinedPipeline(org.combined_pipeline)}
                </span>
              ) : null}
            </div>
            <p className="text-xs text-slate-600 dark:text-zinc-400">
              {usesAiGlobal ? (
                <>
                  Modo IA:{" "}
                  <strong className="font-medium text-slate-800 dark:text-zinc-200">
                    {config.ai.enabled
                      ? `${translateAiProviderKind(config.ai.primary_provider.provider_kind)} (${config.ai.primary_provider.model}) · ${translateAiPipelineMode(config.ai.pipeline_mode)}`
                      : "Desactivado en Ajustes"}
                  </strong>{" "}
                  · Contenido a IA:{" "}
                  {config.ai.send_document_content ? "Sí" : "Solo nombres"} ·
                  Watcher automático:{" "}
                  {config.ai.allow_auto_watcher_ai ? "Activo" : "Solo manual"}
                </>
              ) : (
                <>
                  Lectura interna de documentos (.txt, .md, .docx, .pdf):{" "}
                  <strong className="font-medium text-slate-800 dark:text-zinc-200">
                    {org.enable_content_scan
                      ? `Activada (hasta ${org.max_content_scan_mb} MB)`
                      : "Desactivada"}
                  </strong>{" "}
                  · Exclusiones globales: {config.global_exclusions.length}
                </>
              )}
            </p>
          </div>
        </div>

        <button
          type="button"
          onClick={onOpenSettings}
          className="inline-flex items-center gap-2 rounded-lg border border-slate-200 dark:border-zinc-700 bg-slate-50 dark:bg-zinc-800 px-3.5 py-2 text-xs font-medium text-slate-700 dark:text-zinc-200 hover:bg-slate-100 dark:hover:bg-zinc-700 transition-colors shrink-0"
        >
          <SlidersHorizontal className="h-3.5 w-3.5 text-sky-600 dark:text-sky-400" />
          <span>Configurar inteligencia</span>
        </button>
      </section>

      <section className="rounded-xl border border-slate-200/90 dark:border-zinc-800 bg-white dark:bg-zinc-900 shadow-xs overflow-hidden">
        <div className="flex items-center justify-between px-5 py-3.5 border-b border-slate-200/80 dark:border-zinc-800">
          <div>
            <h2 className="text-sm font-semibold text-slate-900 dark:text-zinc-100">
              Últimos movimientos
            </h2>
            <p className="text-xs text-slate-500 dark:text-zinc-400">
              Traza origen → destino exacta con acceso rápido al Explorador de Windows y reversión.
            </p>
          </div>
          <button
            type="button"
            onClick={onOpenHistory}
            className="text-xs font-medium text-sky-600 dark:text-sky-400 hover:underline"
          >
            Ver historial completo
          </button>
        </div>

        {lastFive.length === 0 ? (
          <div className="p-8 text-center text-sm text-slate-500 dark:text-zinc-400">
            Aún no se han ejecutado acciones. Agrega una carpeta y prueba tus reglas o modos inteligentes con el Simulador.
          </div>
        ) : (
          <div className="divide-y divide-slate-200/80 dark:divide-zinc-800">
            {lastFive.map((entry) => {
              const canUndo = entry.status === "applied";
              const isTrash = entry.status === "manual_recycle_bin";
              const targetToReveal =
                entry.status === "undone"
                  ? entry.source_path
                  : (entry.dest_path ?? entry.source_path);
              const badgeLabel =
                entry.strategy_label.trim().length > 0
                  ? entry.strategy_label
                  : entry.rule_name;

              return (
                <div
                  key={entry.id}
                  className="flex flex-col lg:flex-row lg:items-center justify-between gap-3 px-5 py-3.5 hover:bg-slate-50/70 dark:hover:bg-zinc-800/40 transition-colors"
                >
                  <div className="min-w-0 flex-1 space-y-1.5">
                    <div className="flex flex-wrap items-center gap-2">
                      <ActionBadge kind={entry.action_type} />
                      <StatusBadge status={entry.status} />
                      <StrategyBadge label={badgeLabel} />
                      <span className="text-sm font-semibold text-slate-900 dark:text-zinc-100 truncate">
                        {basenameFromPath(entry.source_path)}
                      </span>
                      <span className="text-xs text-slate-500 dark:text-zinc-400 tabular-nums">
                        {formatBytes(entry.file_size)} · {formatUnixTimestamp(entry.timestamp)}
                      </span>
                    </div>

                    <div className="flex flex-wrap items-center gap-1.5 text-[11px] font-mono text-slate-600 dark:text-zinc-400">
                      <span className="px-1.5 py-0.5 rounded bg-slate-100 dark:bg-zinc-800 text-slate-700 dark:text-zinc-300 truncate max-w-md">
                        De: {entry.source_path}
                      </span>
                      <ArrowRight className="h-3.5 w-3.5 text-slate-400 shrink-0" />
                      <span className="px-1.5 py-0.5 rounded bg-sky-50 dark:bg-sky-950/50 text-sky-700 dark:text-sky-300 truncate max-w-md">
                        A: {entry.dest_path ?? "Papelera de Reciclaje"}
                      </span>
                    </div>
                  </div>

                  <div className="flex flex-wrap items-center gap-2 shrink-0">
                    {!isTrash ? (
                      <button
                        type="button"
                        onClick={() => onRevealInExplorer(targetToReveal)}
                        title="Abrir ubicación en el Explorador de Windows"
                        className="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 dark:border-zinc-700 bg-white dark:bg-zinc-800 px-2.5 py-1.5 text-xs font-medium text-slate-700 dark:text-zinc-200 hover:bg-slate-50 dark:hover:bg-zinc-700 transition-colors"
                      >
                        <FolderOpen className="h-3.5 w-3.5 text-sky-600 dark:text-sky-400" />
                        <span>Explorador</span>
                      </button>
                    ) : null}

                    {isTrash ? (
                      <span className="text-xs text-amber-700 dark:text-amber-300">
                        Recuperar desde Papelera de Windows
                      </span>
                    ) : (
                      <button
                        type="button"
                        disabled={!canUndo || undoingId === entry.id}
                        onClick={() => onUndoEntry(entry.id)}
                        className="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 dark:border-zinc-700 bg-white dark:bg-zinc-800 px-3 py-1.5 text-xs font-medium text-slate-700 dark:text-zinc-200 hover:bg-slate-50 dark:hover:bg-zinc-700 disabled:opacity-40 disabled:cursor-not-allowed transition-colors"
                      >
                        <RotateCcw className="h-3.5 w-3.5" />
                        <span>
                          {undoingId === entry.id ? "Revirtiendo..." : "Deshacer"}
                        </span>
                      </button>
                    )}
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </section>
    </div>
  );
}
