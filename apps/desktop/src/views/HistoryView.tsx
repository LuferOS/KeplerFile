import { useCallback, useEffect, useMemo, useState } from "react";
import {
  ArrowRight,
  Calendar,
  Copy,
  Filter,
  FolderOpen,
  Layers,
  RotateCcw,
  Search,
  X,
} from "lucide-react";
import { keplerApi, normalizeIpcError } from "../api/kepler";
import { ActionBadge, StatusBadge, StrategyBadge } from "../components/Badges";
import { ConfirmDialog } from "../components/ConfirmDialog";
import type {
  HistoryEntry,
  HistoryFilter,
  HistoryStatus,
  PlannedActionKind,
  RulesConfig,
} from "../types/ipc";
import {
  basenameFromPath,
  formatBytes,
  formatUnixTimestamp,
} from "../utils/format";

interface HistoryViewProps {
  config: RulesConfig;
  historyVersion: number;
  undoingId: string | null;
  undoingBatchId: string | null;
  onUndoEntry: (entryId: string) => Promise<void>;
  onUndoBatch: (batchId: string) => Promise<void>;
  onRevealInExplorer: (path: string) => Promise<void>;
  onCopyPath: (path: string) => Promise<void>;
  onNotifyError: (code: string, message: string) => void;
}

function parseDateBoundary(rawDate: string, endOfDay: boolean): number | null {
  if (!rawDate) {
    return null;
  }
  const parts = rawDate.split("-").map(Number);
  if (parts.length !== 3 || parts.some((n) => Number.isNaN(n))) {
    return null;
  }
  const [year, month, day] = parts;
  const dt = endOfDay
    ? new Date(year, month - 1, day, 23, 59, 59)
    : new Date(year, month - 1, day, 0, 0, 0);
  return Math.floor(dt.getTime() / 1000);
}

export function HistoryView({
  config,
  historyVersion,
  undoingId,
  undoingBatchId,
  onUndoEntry,
  onUndoBatch,
  onRevealInExplorer,
  onCopyPath,
  onNotifyError,
}: HistoryViewProps) {
  const [entries, setEntries] = useState<HistoryEntry[]>([]);
  const [loading, setLoading] = useState(false);
  const [query, setQuery] = useState("");
  const [folderFilter, setFolderFilter] = useState("");
  const [actionFilter, setActionFilter] = useState<"" | PlannedActionKind>("");
  const [statusFilter, setStatusFilter] = useState<"" | HistoryStatus>("");
  const [dateFrom, setDateFrom] = useState("");
  const [dateTo, setDateTo] = useState("");
  const [batchFilter, setBatchFilter] = useState("");
  const [confirmBatchId, setConfirmBatchId] = useState<string | null>(null);

  const loadHistory = useCallback(async () => {
    setLoading(true);
    try {
      const filter: HistoryFilter = {
        folder_id: folderFilter || null,
        action_type: actionFilter || null,
        status: statusFilter || null,
        batch_id: batchFilter.trim() || null,
        query: query.trim() || null,
        date_from: parseDateBoundary(dateFrom, false),
        date_to: parseDateBoundary(dateTo, true),
        limit: 300,
        offset: 0,
      };
      const rows = await keplerApi.getHistory(filter);
      setEntries(rows);
    } catch (err) {
      const ipc = normalizeIpcError(err);
      onNotifyError(ipc.code, ipc.message);
    } finally {
      setLoading(false);
    }
  }, [
    actionFilter,
    batchFilter,
    dateFrom,
    dateTo,
    folderFilter,
    onNotifyError,
    query,
    statusFilter,
  ]);

  useEffect(() => {
    const timer = window.setTimeout(() => {
      void loadHistory();
    }, 120);
    return () => window.clearTimeout(timer);
  }, [loadHistory, historyVersion]);

  const folderOptions = useMemo(() => {
    const map = new Map<string, string>();
    for (const folder of config.watched_folders) {
      map.set(folder.id, folder.name);
    }
    for (const entry of entries) {
      if (entry.folder_id && !map.has(entry.folder_id)) {
        map.set(
          entry.folder_id,
          entry.folder_name || entry.folder_id
        );
      }
    }
    return Array.from(map.entries()).map(([id, name]) => ({ id, name }));
  }, [config.watched_folders, entries]);

  const activeBatchReversibleCount = useMemo(() => {
    const targetBatch = batchFilter.trim();
    if (!targetBatch) {
      return 0;
    }
    return entries.filter(
      (e) => e.batch_id === targetBatch && e.status === "applied"
    ).length;
  }, [entries, batchFilter]);

  const hasAnyFilter =
    query.trim().length > 0 ||
    folderFilter.length > 0 ||
    actionFilter.length > 0 ||
    statusFilter.length > 0 ||
    dateFrom.length > 0 ||
    dateTo.length > 0 ||
    batchFilter.trim().length > 0;

  const handleClearFilters = () => {
    setQuery("");
    setFolderFilter("");
    setActionFilter("");
    setStatusFilter("");
    setDateFrom("");
    setDateTo("");
    setBatchFilter("");
  };

  const handleConfirmBatchUndo = async () => {
    if (!confirmBatchId) {
      return;
    }
    await onUndoBatch(confirmBatchId);
    setConfirmBatchId(null);
  };

  return (
    <div className="space-y-6">
      <div className="flex flex-col sm:flex-row sm:items-center sm:justify-between gap-4">
        <div>
          <h1 className="text-2xl font-semibold tracking-tight text-slate-900 dark:text-zinc-100">
            Historial y Deshacer
          </h1>
          <p className="mt-1 text-sm text-slate-600 dark:text-zinc-400">
            Diario SQLite con origen exacto, destino exacto, estrategia aplicada y acceso directo al Explorador.
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          {hasAnyFilter ? (
            <button
              type="button"
              onClick={handleClearFilters}
              className="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 dark:border-zinc-700 bg-white dark:bg-zinc-900 px-3 py-2 text-xs font-medium text-slate-700 dark:text-zinc-200 hover:bg-slate-50 dark:hover:bg-zinc-800 transition-colors"
            >
              <X className="h-3.5 w-3.5" />
              <span>Limpiar filtros</span>
            </button>
          ) : null}

          {batchFilter.trim().length > 0 && activeBatchReversibleCount > 0 ? (
            <button
              type="button"
              disabled={undoingBatchId === batchFilter.trim()}
              onClick={() => setConfirmBatchId(batchFilter.trim())}
              className="inline-flex items-center gap-2 rounded-lg bg-amber-600 hover:bg-amber-700 px-4 py-2 text-sm font-medium text-white shadow-xs disabled:opacity-50 transition-colors"
            >
              <Layers className="h-4 w-4" />
              <span>
                Deshacer lote completo ({activeBatchReversibleCount})
              </span>
            </button>
          ) : null}
        </div>
      </div>

      <section className="rounded-xl border border-slate-200/90 dark:border-zinc-800 bg-white dark:bg-zinc-900 p-4 shadow-xs space-y-3">
        <div className="grid grid-cols-1 md:grid-cols-4 gap-3">
          <div className="relative md:col-span-2">
            <Search className="h-4 w-4 text-slate-400 absolute left-3 top-2.5" />
            <input
              type="text"
              value={query}
              onChange={(event) => setQuery(event.target.value)}
              placeholder="Buscar archivo, ruta origen/destino, regla o tema..."
              className="w-full rounded-lg border border-slate-200 dark:border-zinc-700 bg-slate-50 dark:bg-zinc-950 pl-9 pr-3 py-2 text-xs text-slate-900 dark:text-zinc-100"
            />
          </div>

          <select
            value={folderFilter}
            onChange={(event) => setFolderFilter(event.target.value)}
            aria-label="Filtrar por carpeta vigilada"
            className="rounded-lg border border-slate-200 dark:border-zinc-700 bg-slate-50 dark:bg-zinc-950 px-3 py-2 text-xs text-slate-800 dark:text-zinc-200"
          >
            <option value="">Todas las carpetas</option>
            {folderOptions.map((opt) => (
              <option key={opt.id} value={opt.id}>
                {opt.name}
              </option>
            ))}
          </select>

          <select
            value={actionFilter}
            onChange={(event) =>
              setActionFilter(event.target.value as "" | PlannedActionKind)
            }
            aria-label="Filtrar por tipo de acción"
            className="rounded-lg border border-slate-200 dark:border-zinc-700 bg-slate-50 dark:bg-zinc-950 px-3 py-2 text-xs text-slate-800 dark:text-zinc-200"
          >
            <option value="">Todas las acciones</option>
            <option value="move">Mover</option>
            <option value="copy">Copiar</option>
            <option value="rename">Renombrar</option>
            <option value="trash">Papelera</option>
          </select>
        </div>

        <div className="grid grid-cols-1 md:grid-cols-4 gap-3">
          <select
            value={statusFilter}
            onChange={(event) =>
              setStatusFilter(event.target.value as "" | HistoryStatus)
            }
            aria-label="Filtrar por estado"
            className="rounded-lg border border-slate-200 dark:border-zinc-700 bg-slate-50 dark:bg-zinc-950 px-3 py-2 text-xs text-slate-800 dark:text-zinc-200"
          >
            <option value="">Todos los estados</option>
            <option value="applied">Aplicada</option>
            <option value="undone">Deshecha</option>
            <option value="manual_recycle_bin">En Papelera</option>
            <option value="failed">Fallida</option>
          </select>

          <div className="relative flex items-center">
            <Calendar className="h-3.5 w-3.5 text-slate-400 absolute left-3 pointer-events-none" />
            <input
              type="date"
              value={dateFrom}
              onChange={(event) => setDateFrom(event.target.value)}
              aria-label="Fecha desde"
              title="Fecha desde"
              className="w-full rounded-lg border border-slate-200 dark:border-zinc-700 bg-slate-50 dark:bg-zinc-950 pl-8 pr-2.5 py-2 text-xs text-slate-900 dark:text-zinc-100"
            />
          </div>

          <div className="relative flex items-center">
            <Calendar className="h-3.5 w-3.5 text-slate-400 absolute left-3 pointer-events-none" />
            <input
              type="date"
              value={dateTo}
              onChange={(event) => setDateTo(event.target.value)}
              aria-label="Fecha hasta"
              title="Fecha hasta"
              className="w-full rounded-lg border border-slate-200 dark:border-zinc-700 bg-slate-50 dark:bg-zinc-950 pl-8 pr-2.5 py-2 text-xs text-slate-900 dark:text-zinc-100"
            />
          </div>

          <div className="relative flex items-center">
            <Filter className="h-3.5 w-3.5 text-slate-400 absolute left-3 pointer-events-none" />
            <input
              type="text"
              value={batchFilter}
              onChange={(event) => setBatchFilter(event.target.value)}
              placeholder="Filtrar por batch_id..."
              className="w-full rounded-lg border border-slate-200 dark:border-zinc-700 bg-slate-50 dark:bg-zinc-950 pl-8 pr-8 py-2 text-xs font-mono text-slate-900 dark:text-zinc-100"
            />
            {batchFilter ? (
              <button
                type="button"
                onClick={() => setBatchFilter("")}
                title="Limpiar filtro de lote"
                className="absolute right-2 text-slate-400 hover:text-slate-700 dark:hover:text-zinc-200"
              >
                <X className="h-3.5 w-3.5" />
              </button>
            ) : null}
          </div>
        </div>
      </section>

      <section className="rounded-xl border border-slate-200/90 dark:border-zinc-800 bg-white dark:bg-zinc-900 shadow-xs overflow-hidden">
        <div className="px-5 py-3 border-b border-slate-200/80 dark:border-zinc-800 flex items-center justify-between text-xs text-slate-500 dark:text-zinc-400">
          <span>
            {loading
              ? "Consultando history.db..."
              : `${entries.length} registros mostrados`}
          </span>
        </div>

        {entries.length === 0 ? (
          <div className="p-8 text-center text-sm text-slate-500 dark:text-zinc-400">
            No hay movimientos que coincidan con los filtros seleccionados.
          </div>
        ) : (
          <div className="divide-y divide-slate-200/75 dark:divide-zinc-800">
            {entries.map((entry) => {
              const isApplied = entry.status === "applied";
              const isTrash = entry.status === "manual_recycle_bin";
              const batchCount = entries.filter(
                (e) => e.batch_id === entry.batch_id && e.status === "applied"
              ).length;
              const strategyText =
                entry.strategy_label.trim().length > 0
                  ? entry.strategy_label
                  : entry.rule_name;
              const activePath =
                entry.status === "undone"
                  ? entry.source_path
                  : (entry.dest_path ?? entry.source_path);
              const fileName = basenameFromPath(
                entry.dest_path ?? entry.source_path
              );

              return (
                <div
                  key={entry.id}
                  className="p-4 lg:p-5 space-y-3 hover:bg-slate-50/70 dark:hover:bg-zinc-800/35 transition-colors"
                >
                  <div className="flex flex-col lg:flex-row lg:items-center justify-between gap-3">
                    <div className="min-w-0 flex-1">
                      <div className="flex flex-wrap items-center gap-2">
                        <span className="text-sm font-semibold text-slate-900 dark:text-zinc-100 truncate">
                          {fileName}
                        </span>
                        <ActionBadge kind={entry.action_type} />
                        <StatusBadge status={entry.status} />
                        <StrategyBadge label={strategyText} />
                        {entry.folder_name ? (
                          <span className="rounded-md bg-slate-100 dark:bg-zinc-800 px-2 py-0.5 text-[11px] font-medium text-slate-600 dark:text-zinc-300">
                            {entry.folder_name}
                          </span>
                        ) : null}
                      </div>
                      <div className="mt-1 flex flex-wrap items-center gap-2 text-[11px] text-slate-500 dark:text-zinc-400">
                        <span>{formatUnixTimestamp(entry.timestamp)}</span>
                        <span>·</span>
                        <span className="tabular-nums">
                          {formatBytes(entry.file_size)}
                        </span>
                        <span>·</span>
                        <button
                          type="button"
                          onClick={() => setBatchFilter(entry.batch_id)}
                          title={`Filtrar lote ${entry.batch_id}`}
                          className="inline-flex items-center gap-1 rounded bg-slate-100 dark:bg-zinc-800 px-1.5 py-0.5 font-mono text-[10px] text-slate-600 dark:text-zinc-300 hover:bg-sky-50 dark:hover:bg-sky-950/60"
                        >
                          Lote: {entry.batch_id.slice(0, 8)}
                        </button>
                      </div>
                    </div>

                    <div className="flex flex-wrap items-center gap-1.5 shrink-0">
                      <button
                        type="button"
                        onClick={() => void onCopyPath(activePath)}
                        title="Copiar ruta exacta"
                        className="inline-flex items-center gap-1 rounded-lg border border-slate-200 dark:border-zinc-700 bg-white dark:bg-zinc-800 px-2.5 py-1.5 text-xs font-medium text-slate-700 dark:text-zinc-200 hover:bg-slate-50 dark:hover:bg-zinc-700 transition-colors"
                      >
                        <Copy className="h-3.5 w-3.5" />
                        <span>Copiar ruta</span>
                      </button>

                      {!isTrash ? (
                        <button
                          type="button"
                          onClick={() => void onRevealInExplorer(activePath)}
                          title="Abrir ubicación en el Explorador de Windows"
                          className="inline-flex items-center gap-1 rounded-lg border border-slate-200 dark:border-zinc-700 bg-white dark:bg-zinc-800 px-2.5 py-1.5 text-xs font-medium text-slate-700 dark:text-zinc-200 hover:bg-slate-50 dark:hover:bg-zinc-700 transition-colors"
                        >
                          <FolderOpen className="h-3.5 w-3.5 text-sky-600 dark:text-sky-400" />
                          <span>Explorador</span>
                        </button>
                      ) : null}

                      {isTrash ? (
                        <button
                          type="button"
                          disabled
                          title="Los archivos eliminados deben restaurarse manualmente desde la Papelera de Reciclaje de Windows"
                          className="inline-flex items-center gap-1 rounded-lg border border-amber-200 dark:border-amber-900 bg-amber-50/70 dark:bg-amber-950/40 px-2.5 py-1.5 text-xs text-amber-700 dark:text-amber-300 cursor-not-allowed"
                        >
                          <RotateCcw className="h-3.5 w-3.5" />
                          <span>Restaurar en Papelera</span>
                        </button>
                      ) : (
                        <>
                          <button
                            type="button"
                            disabled={!isApplied || undoingId === entry.id}
                            onClick={() => void onUndoEntry(entry.id)}
                            className="inline-flex items-center gap-1 rounded-lg border border-slate-200 dark:border-zinc-700 bg-white dark:bg-zinc-800 px-2.5 py-1.5 text-xs font-medium text-slate-700 dark:text-zinc-200 hover:bg-slate-50 dark:hover:bg-zinc-700 disabled:opacity-40 disabled:cursor-not-allowed transition-colors"
                          >
                            <RotateCcw className="h-3.5 w-3.5" />
                            <span>
                              {undoingId === entry.id
                                ? "Revirtiendo..."
                                : "Deshacer"}
                            </span>
                          </button>

                          {isApplied && batchCount > 1 ? (
                            <button
                              type="button"
                              disabled={undoingBatchId === entry.batch_id}
                              onClick={() => setConfirmBatchId(entry.batch_id)}
                              title="Deshacer lote completo"
                              className="inline-flex items-center gap-1 rounded-lg border border-amber-200 dark:border-amber-900 bg-amber-50 dark:bg-amber-950/50 px-2.5 py-1.5 text-xs font-medium text-amber-700 dark:text-amber-300 hover:bg-amber-100 dark:hover:bg-amber-900/60 disabled:opacity-40 transition-colors"
                            >
                              <Layers className="h-3.5 w-3.5" />
                              <span>Lote ({batchCount})</span>
                            </button>
                          ) : null}
                        </>
                      )}
                    </div>
                  </div>

                  <div className="grid grid-cols-1 lg:grid-cols-[1fr_auto_1fr] items-stretch gap-2.5">
                    <div className="rounded-lg border border-slate-200/80 dark:border-zinc-800 bg-slate-50 dark:bg-zinc-950/60 px-3 py-2">
                      <p className="text-[10px] font-semibold uppercase tracking-wide text-slate-500 dark:text-zinc-400">
                        De (Dónde estaba)
                      </p>
                      <p className="mt-1 font-mono text-[11px] text-slate-700 dark:text-zinc-300 break-all">
                        {entry.source_path}
                      </p>
                    </div>

                    <div className="hidden lg:flex items-center justify-center px-1 text-slate-400">
                      <ArrowRight className="h-4 w-4" />
                    </div>

                    <div className="rounded-lg border border-sky-200/80 dark:border-sky-900/70 bg-sky-50/40 dark:bg-sky-950/25 px-3 py-2">
                      <p className="text-[10px] font-semibold uppercase tracking-wide text-sky-700 dark:text-sky-400">
                        A (A dónde se movió)
                      </p>
                      <p className="mt-1 font-mono text-[11px] text-sky-900 dark:text-sky-200 break-all">
                        {entry.dest_path ?? "Papelera de Reciclaje de Windows"}
                      </p>
                    </div>
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </section>

      <ConfirmDialog
        open={confirmBatchId !== null}
        title="Deshacer lote completo"
        description={
          confirmBatchId
            ? `Se revertirán de forma transaccional todas las acciones reversibles del lote ${confirmBatchId} en orden inverso, verificando tamaño y ausencia de colisiones.`
            : ""
        }
        confirmLabel="Deshacer lote"
        destructive
        busy={undoingBatchId !== null}
        onConfirm={() => void handleConfirmBatchUndo()}
        onCancel={() => setConfirmBatchId(null)}
      />
    </div>
  );
}
