import { useCallback, useEffect, useState } from "react";
import { keplerApi, normalizeIpcError } from "./api/kepler";
import { Sidebar } from "./components/Sidebar";
import { ToastHost, type ToastMessage } from "./components/ToastHost";
import { UpdateBanner } from "./components/UpdateBanner";
import type {
  AppStatusDto,
  HistoryEntry,
  NavTab,
  RulesConfig,
  ThemeMode,
  UpdateCheckResult,
  UpdateProgressPayload,
} from "./types/ipc";
import { EMPTY_CONFIG } from "./utils/format";
import { DashboardView } from "./views/DashboardView";
import { FoldersView } from "./views/FoldersView";
import { HistoryView } from "./views/HistoryView";
import { RulesView } from "./views/RulesView";
import { SettingsView } from "./views/SettingsView";
import { SimulatorView } from "./views/SimulatorView";

const THEME_STORAGE_KEY = "keplerfile-theme";

function loadInitialTheme(): ThemeMode {
  const saved = localStorage.getItem(THEME_STORAGE_KEY);
  if (saved === "light" || saved === "dark" || saved === "system") {
    return saved;
  }
  return "system";
}

export default function App() {
  const [activeTab, setActiveTab] = useState<NavTab>("dashboard");
  const [sidebarCollapsed, setSidebarCollapsed] = useState<boolean>(
    () => window.innerWidth < 960
  );
  const [theme, setTheme] = useState<ThemeMode>(loadInitialTheme);
  const [status, setStatus] = useState<AppStatusDto | null>(null);
  const [config, setConfig] = useState<RulesConfig>(EMPTY_CONFIG);
  const [history, setHistory] = useState<HistoryEntry[]>([]);
  const [historyVersion, setHistoryVersion] = useState(0);
  const [toasts, setToasts] = useState<ToastMessage[]>([]);
  const [busyPause, setBusyPause] = useState(false);
  const [undoingId, setUndoingId] = useState<string | null>(null);
  const [undoingBatchId, setUndoingBatchId] = useState<string | null>(null);
  const [simulatorFolderId, setSimulatorFolderId] = useState<string | null>(null);
  const [simulatorToken, setSimulatorToken] = useState(0);
  const [updateResult, setUpdateResult] = useState<UpdateCheckResult | null>(null);
  const [updateBannerVisible, setUpdateBannerVisible] = useState(false);
  const [checkingUpdates, setCheckingUpdates] = useState(false);
  const [installingUpdate, setInstallingUpdate] = useState(false);
  const [updateProgress, setUpdateProgress] = useState<UpdateProgressPayload | null>(null);

  const pushToast = useCallback((toast: Omit<ToastMessage, "id">) => {
    const id = crypto.randomUUID();
    setToasts((prev) => [...prev.slice(-3), { ...toast, id }]);
    window.setTimeout(() => {
      setToasts((prev) => prev.filter((item) => item.id !== id));
    }, 5000);
  }, []);

  const notifyError = useCallback(
    (code: string, message: string) => {
      pushToast({
        variant: "error",
        title: "Error de operación",
        code,
        description: message,
      });
    },
    [pushToast]
  );

  const notifySuccess = useCallback(
    (title: string, description?: string) => {
      pushToast({
        variant: "success",
        title,
        description,
      });
    },
    [pushToast]
  );

  const refreshStatusAndConfig = useCallback(async () => {
    try {
      const [nextStatus, nextConfig] = await Promise.all([
        keplerApi.getAppStatus(),
        keplerApi.getConfig(),
      ]);
      setStatus(nextStatus);
      setConfig(nextConfig);
    } catch (err) {
      const ipc = normalizeIpcError(err);
      notifyError(ipc.code, ipc.message);
    }
  }, [notifyError]);

  const refreshHistory = useCallback(async () => {
    try {
      const rows = await keplerApi.getHistory({ limit: 50, offset: 0 });
      setHistory(rows);
      setHistoryVersion((v) => v + 1);
    } catch (err) {
      const ipc = normalizeIpcError(err);
      notifyError(ipc.code, ipc.message);
    }
  }, [notifyError]);

  useEffect(() => {
    const media = window.matchMedia("(prefers-color-scheme: dark)");
    const apply = () => {
      const useDark = theme === "dark" || (theme === "system" && media.matches);
      document.documentElement.classList.toggle("dark", useDark);
    };
    apply();
    localStorage.setItem(THEME_STORAGE_KEY, theme);
    media.addEventListener("change", apply);
    return () => media.removeEventListener("change", apply);
  }, [theme]);

  useEffect(() => {
    const onResize = () => {
      if (window.innerWidth < 860) {
        setSidebarCollapsed(true);
      }
    };
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  }, []);

  useEffect(() => {
    let active = true;
    const unlisteners: Array<() => void> = [];

    const bootstrap = async () => {
      await Promise.all([refreshStatusAndConfig(), refreshHistory()]);
      try {
        const shouldOpenDryRun = await keplerApi.consumePendingOpenDryRun();
        if (active && shouldOpenDryRun) {
          setSimulatorFolderId("");
          setSimulatorToken((t) => t + 1);
          setActiveTab("simulator");
        }
      } catch (err) {
        const ipc = normalizeIpcError(err);
        notifyError(ipc.code, ipc.message);
      }

      const uStatus = await keplerApi.onStatusChanged(() => {
        if (active) {
          void refreshStatusAndConfig();
        }
      });
      if (!active) {
        uStatus();
      } else {
        unlisteners.push(uStatus);
      }

      const uHistory = await keplerApi.onHistoryUpdated(() => {
        if (active) {
          void refreshHistory();
          void refreshStatusAndConfig();
        }
      });
      if (!active) {
        uHistory();
      } else {
        unlisteners.push(uHistory);
      }

      const uDryRun = await keplerApi.onOpenDryRun(() => {
        if (active) {
          setSimulatorFolderId("");
          setSimulatorToken((t) => t + 1);
          setActiveTab("simulator");
        }
      });
      if (!active) {
        uDryRun();
      } else {
        unlisteners.push(uDryRun);
      }

      const uUpdateProgress = await keplerApi.onUpdateProgress((payload) => {
        if (active) {
          setUpdateProgress(payload);
        }
      });
      if (!active) {
        uUpdateProgress();
      } else {
        unlisteners.push(uUpdateProgress);
      }

      try {
        const silentUpdate = await keplerApi.checkForUpdates(false);
        if (active) {
          setUpdateResult(silentUpdate);
          if (silentUpdate.available && !silentUpdate.ignored && silentUpdate.version) {
            setUpdateBannerVisible(true);
          }
        }
      } catch {
      }
    };

    void bootstrap();

    return () => {
      active = false;
      for (const unlisten of unlisteners) {
        unlisten();
      }
    };
  }, [notifyError, refreshHistory, refreshStatusAndConfig]);

  const handleTogglePause = async () => {
    const currentPaused = status?.global_paused ?? config.global_paused;
    setBusyPause(true);
    try {
      const nextPaused = await keplerApi.setWatcherPaused(!currentPaused);
      await refreshStatusAndConfig();
      notifySuccess(nextPaused ? "Vigilancia pausada" : "Vigilancia reanudada");
    } catch (err) {
      const ipc = normalizeIpcError(err);
      notifyError(ipc.code, ipc.message);
    } finally {
      setBusyPause(false);
    }
  };

  const handleSaveConfig = async (next: RulesConfig, successTitle: string) => {
    try {
      const saved = await keplerApi.saveConfig(next);
      setConfig(saved);
      await refreshStatusAndConfig();
      notifySuccess(successTitle);
    } catch (err) {
      const ipc = normalizeIpcError(err);
      notifyError(ipc.code, ipc.message);
      throw ipc;
    }
  };

  const handleReplaceConfig = (saved: RulesConfig, successTitle: string) => {
    setConfig(saved);
    void refreshStatusAndConfig();
    notifySuccess(successTitle);
  };

  const handleExecuteFoldersNow = async (folderIds: string[]) => {
    let totalExecuted = 0;
    let totalLocked = 0;
    try {
      for (const folderId of folderIds) {
        const report = await keplerApi.executeFolderNow(folderId);
        totalExecuted += report.executed.length;
        totalLocked += report.locked_files.length;
      }
      await Promise.all([refreshHistory(), refreshStatusAndConfig()]);
      notifySuccess(
        "Ejecución completada",
        `${totalExecuted} acciones registradas en history.db${
          totalLocked > 0 ? ` · ${totalLocked} omitidos por bloqueo` : ""
        }.`
      );
    } catch (err) {
      const ipc = normalizeIpcError(err);
      notifyError(ipc.code, ipc.message);
    }
  };

  const handleUndoEntry = async (entryId: string) => {
    setUndoingId(entryId);
    try {
      await keplerApi.undoEntry(entryId);
      await Promise.all([refreshHistory(), refreshStatusAndConfig()]);
      notifySuccess("Acción revertida", "El archivo regresó a su ruta original.");
    } catch (err) {
      const ipc = normalizeIpcError(err);
      notifyError(ipc.code, ipc.message);
    } finally {
      setUndoingId(null);
    }
  };

  const handleUndoBatch = async (batchId: string) => {
    setUndoingBatchId(batchId);
    try {
      const report = await keplerApi.undoBatch(batchId);
      await Promise.all([refreshHistory(), refreshStatusAndConfig()]);
      notifySuccess(
        "Lote revertido",
        `${report.reverted.length} acciones deshechas${
          report.manual_recycle_bin.length > 0
            ? ` · ${report.manual_recycle_bin.length} en Papelera`
            : ""
        }.`
      );
    } catch (err) {
      const ipc = normalizeIpcError(err);
      notifyError(ipc.code, ipc.message);
    } finally {
      setUndoingBatchId(null);
    }
  };

  const handleToggleAutostart = async (enabled: boolean) => {
    try {
      const actual = await keplerApi.setAutostartEnabled(enabled);
      await refreshStatusAndConfig();
      notifySuccess(
        actual ? "Inicio automático habilitado" : "Inicio automático deshabilitado"
      );
    } catch (err) {
      const ipc = normalizeIpcError(err);
      notifyError(ipc.code, ipc.message);
    }
  };

  const handleRevealInExplorer = async (path: string) => {
    try {
      await keplerApi.revealInExplorer(path);
    } catch (err) {
      const ipc = normalizeIpcError(err);
      notifyError(ipc.code, ipc.message);
    }
  };

  const handleCopyPath = async (path: string) => {
    try {
      await navigator.clipboard.writeText(path);
      notifySuccess("Ruta copiada", path);
    } catch {
      notifyError("CLIPBOARD_ERROR", "No se pudo copiar la ruta al portapapeles.");
    }
  };

  const handleOpenSimulator = (folderId: string | null = null) => {
    setSimulatorFolderId(folderId ?? "");
    setSimulatorToken((t) => t + 1);
    setActiveTab("simulator");
  };

  const handleCheckForUpdates = async (force: boolean) => {
    setCheckingUpdates(true);
    try {
      const result = await keplerApi.checkForUpdates(force);
      setUpdateResult(result);
      if (result.available && result.version) {
        if (force || !result.ignored) {
          setUpdateBannerVisible(true);
        }
        if (force) {
          notifySuccess(
            `Nueva versión v${result.version} disponible`,
            "Puedes descargar e instalar la actualización desde el banner superior."
          );
        }
      } else if (force) {
        setUpdateBannerVisible(false);
        notifySuccess(
          "KeplerFile está actualizado",
          `Ya tienes instalada la versión más reciente (v${result.current_version}).`
        );
      }
    } catch (err) {
      if (force) {
        const ipc = normalizeIpcError(err);
        notifyError(ipc.code, ipc.message);
      }
    } finally {
      setCheckingUpdates(false);
    }
  };

  const handleInstallUpdate = async () => {
    setInstallingUpdate(true);
    setUpdateProgress({
      stage: "downloading",
      downloaded_bytes: 0,
      total_bytes: null,
    });
    try {
      await keplerApi.installAvailableUpdate();
    } catch (err) {
      const ipc = normalizeIpcError(err);
      notifyError(ipc.code, ipc.message);
      setInstallingUpdate(false);
      setUpdateProgress(null);
    }
  };

  const handleIgnoreUpdateVersion = async (version: string) => {
    if (!version.trim()) {
      return;
    }
    try {
      const updated = await keplerApi.ignoreUpdateVersion(version);
      setConfig(updated);
      setUpdateBannerVisible(false);
      setUpdateResult((prev) => (prev ? { ...prev, ignored: true } : prev));
      notifySuccess("Versión ignorada", `No volveremos a avisar para v${version}.`);
    } catch (err) {
      const ipc = normalizeIpcError(err);
      notifyError(ipc.code, ipc.message);
    }
  };

  const handleClearIgnoredUpdate = async () => {
    await handleSaveConfig(
      {
        ...config,
        ignored_update_version: null,
      },
      "Versión ignorada restablecida"
    );
    setUpdateResult((prev) => (prev ? { ...prev, ignored: false } : prev));
  };

  return (
    <div className="flex h-screen overflow-hidden bg-[#f3f5f8] dark:bg-zinc-950 text-slate-900 dark:text-zinc-100">
      <Sidebar
        activeTab={activeTab}
        collapsed={sidebarCollapsed}
        globalPaused={status?.global_paused ?? config.global_paused}
        busyPause={busyPause}
        organizationMode={config.organization.mode}
        schemaVersion={config.schema_version}
        onSelectTab={setActiveTab}
        onToggleCollapsed={() => setSidebarCollapsed((c) => !c)}
        onTogglePause={() => void handleTogglePause()}
      />

      <main className="flex-1 overflow-y-auto p-6 lg:p-8">
        <div className="max-w-7xl mx-auto">
          {updateBannerVisible && updateResult?.available ? (
            <UpdateBanner
              update={updateResult}
              installing={installingUpdate}
              progress={updateProgress}
              onInstall={() => void handleInstallUpdate()}
              onLater={() => setUpdateBannerVisible(false)}
              onIgnoreVersion={(ver) => void handleIgnoreUpdateVersion(ver)}
            />
          ) : null}

          {activeTab === "dashboard" ? (
            <DashboardView
              status={status}
              config={config}
              recentHistory={history}
              busyPause={busyPause}
              undoingId={undoingId}
              onTogglePause={() => void handleTogglePause()}
              onOpenSimulator={() => handleOpenSimulator(null)}
              onOpenHistory={() => setActiveTab("history")}
              onOpenSettings={() => setActiveTab("settings")}
              onUndoEntry={(id) => void handleUndoEntry(id)}
              onRevealInExplorer={(path) => void handleRevealInExplorer(path)}
            />
          ) : null}

          {activeTab === "folders" ? (
            <FoldersView
              config={config}
              onSaveConfig={handleSaveConfig}
              onConfigReplaced={handleReplaceConfig}
              onSimulateFolder={(id) => handleOpenSimulator(id)}
              onExecuteFolderNow={(id) => handleExecuteFoldersNow([id])}
              onNotifyError={notifyError}
            />
          ) : null}

          {activeTab === "rules" ? (
            <RulesView config={config} onSaveConfig={handleSaveConfig} />
          ) : null}

          {activeTab === "simulator" ? (
            <SimulatorView
              config={config}
              initialFolderId={simulatorFolderId}
              autoRunToken={simulatorToken}
              onNotifyError={notifyError}
              onExecuteFoldersNow={handleExecuteFoldersNow}
            />
          ) : null}

          {activeTab === "history" ? (
            <HistoryView
              config={config}
              historyVersion={historyVersion}
              undoingId={undoingId}
              undoingBatchId={undoingBatchId}
              onUndoEntry={handleUndoEntry}
              onUndoBatch={handleUndoBatch}
              onRevealInExplorer={handleRevealInExplorer}
              onCopyPath={handleCopyPath}
              onNotifyError={notifyError}
            />
          ) : null}

          {activeTab === "settings" ? (
            <SettingsView
              status={status}
              config={config}
              theme={theme}
              updateResult={updateResult}
              checkingUpdates={checkingUpdates}
              installingUpdate={installingUpdate}
              onCheckUpdates={(force) => handleCheckForUpdates(force)}
              onInstallUpdate={handleInstallUpdate}
              onClearIgnoredUpdate={handleClearIgnoredUpdate}
              onChangeTheme={setTheme}
              onToggleAutostart={handleToggleAutostart}
              onSaveConfig={handleSaveConfig}
              onConfigImported={(imported) => {
                setConfig(imported);
                void refreshStatusAndConfig();
              }}
              onNotifySuccess={notifySuccess}
              onNotifyError={notifyError}
            />
          ) : null}
        </div>
      </main>

      <ToastHost
        toasts={toasts}
        onDismiss={(id) =>
          setToasts((prev) => prev.filter((item) => item.id !== id))
        }
      />
    </div>
  );
}
