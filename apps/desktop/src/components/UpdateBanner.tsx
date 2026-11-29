import { Clock, DownloadCloud, EyeOff, RefreshCw, Sparkles } from "lucide-react";
import type { UpdateCheckResult, UpdateProgressPayload } from "../types/ipc";
import { formatBytes, translateUpdateStage } from "../utils/format";

interface UpdateBannerProps {
  update: UpdateCheckResult;
  installing: boolean;
  progress: UpdateProgressPayload | null;
  onInstall: () => void;
  onLater: () => void;
  onIgnoreVersion: (version: string) => void;
}

export function UpdateBanner({
  update,
  installing,
  progress,
  onInstall,
  onLater,
  onIgnoreVersion,
}: UpdateBannerProps) {
  if (!update.available || !update.version) {
    return null;
  }

  const pct =
    progress?.total_bytes && progress.total_bytes > 0
      ? Math.min(
          100,
          Math.round((progress.downloaded_bytes / progress.total_bytes) * 100)
        )
      : null;

  return (
    <section
      aria-label="Actualización disponible de KeplerFile"
      className="mb-6 rounded-xl border border-sky-300/90 dark:border-sky-800/90 bg-gradient-to-r from-sky-50 via-white to-indigo-50/70 dark:from-sky-950/70 dark:via-zinc-900 dark:to-indigo-950/50 p-4 shadow-xs"
    >
      <div className="flex flex-col lg:flex-row lg:items-center justify-between gap-4">
        <div className="min-w-0 flex-1 space-y-1.5">
          <div className="flex flex-wrap items-center gap-2">
            <span className="inline-flex items-center gap-1.5 rounded-md bg-sky-600 px-2 py-0.5 text-[11px] font-semibold text-white">
              <Sparkles className="h-3 w-3" />
              <span>Nueva versión disponible</span>
            </span>
            <h2 className="text-sm font-semibold text-slate-900 dark:text-zinc-100">
              KeplerFile v{update.current_version} → v{update.version}
            </h2>
          </div>

          {update.notes && update.notes.trim().length > 0 ? (
            <p className="text-xs text-slate-600 dark:text-zinc-300 line-clamp-3 whitespace-pre-line leading-relaxed">
              {update.notes}
            </p>
          ) : (
            <p className="text-xs text-slate-600 dark:text-zinc-400">
              Hay una actualización oficial firmada lista para instalarse manteniendo tus reglas e historial.
            </p>
          )}

          {installing && progress ? (
            <div className="pt-2 space-y-1.5">
              <div className="flex items-center justify-between text-[11px] font-medium text-sky-800 dark:text-sky-200">
                <span className="inline-flex items-center gap-1.5">
                  <RefreshCw className="h-3 w-3 animate-spin" />
                  <span>{translateUpdateStage(progress.stage)}</span>
                </span>
                <span className="tabular-nums font-mono">
                  {progress.total_bytes
                    ? `${formatBytes(progress.downloaded_bytes)} / ${formatBytes(progress.total_bytes)} (${pct ?? 0}%)`
                    : formatBytes(progress.downloaded_bytes)}
                </span>
              </div>
              <div className="h-2 w-full overflow-hidden rounded-full bg-sky-100 dark:bg-zinc-800">
                <div
                  className="h-full rounded-full bg-sky-600 dark:bg-sky-500 transition-all duration-150"
                  style={{ width: `${pct ?? 35}%` }}
                />
              </div>
            </div>
          ) : null}
        </div>

        <div className="flex flex-wrap items-center gap-2 shrink-0">
          <button
            type="button"
            disabled={installing}
            onClick={onInstall}
            className="inline-flex items-center gap-1.5 rounded-lg bg-sky-600 hover:bg-sky-700 dark:bg-sky-600 dark:hover:bg-sky-500 px-3.5 py-2 text-xs font-medium text-white shadow-xs disabled:opacity-50 transition-colors"
          >
            <DownloadCloud className="h-3.5 w-3.5" />
            <span>{installing ? "Actualizando..." : "Actualizar ahora"}</span>
          </button>

          <button
            type="button"
            disabled={installing}
            onClick={onLater}
            className="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 dark:border-zinc-700 bg-white dark:bg-zinc-800 px-3 py-2 text-xs font-medium text-slate-700 dark:text-zinc-200 hover:bg-slate-50 dark:hover:bg-zinc-700 disabled:opacity-50 transition-colors"
          >
            <Clock className="h-3.5 w-3.5" />
            <span>Más tarde</span>
          </button>

          <button
            type="button"
            disabled={installing}
            onClick={() => onIgnoreVersion(update.version ?? "")}
            className="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 dark:border-zinc-700 bg-white dark:bg-zinc-900 px-3 py-2 text-xs font-medium text-slate-600 dark:text-zinc-300 hover:bg-slate-100 dark:hover:bg-zinc-800 disabled:opacity-50 transition-colors"
          >
            <EyeOff className="h-3.5 w-3.5" />
            <span>Ignorar esta versión</span>
          </button>
        </div>
      </div>
    </section>
  );
}
