import { useEffect, useState } from "react";
import {
  AlertTriangle,
  BrainCircuit,
  Bug,
  Check,
  Code2,
  Copy,
  Database,
  Download,
  ExternalLink,
  FolderOpen,
  GitBranch,
  HeartHandshake,
  MessageCircle,
  Monitor,
  Moon,
  Plus,
  Power,
  RefreshCw,
  RotateCcw,
  Save,
  Settings2,
  ShieldCheck,
  Sparkles,
  Sun,
  Upload,
  X,
} from "lucide-react";
import { keplerApi, normalizeIpcError } from "../api/kepler";
import { AiProviderCard } from "../components/AiProviderCard";
import { ExclusionKindBadge } from "../components/Badges";
import type {
  AiKeyStatusDto,
  AiProviderConfig,
  AiSettings,
  AppStatusDto,
  CategoryDefinition,
  CombinedPipeline,
  DateCriterion,
  DateFormatOption,
  ExclusionEntry,
  ExclusionKind,
  OrganizationMode,
  OrganizationSettings,
  RulesConfig,
  ThemeMode,
  TopicFallbackStrategy,
  UpdateCheckResult,
} from "../types/ipc";
import {
  APP_VERSION,
  defaultAiProviderForKind,
  EXTERNAL_LINKS,
  translateCombinedPipeline,
  translateDateCriterion,
  translateDateFormat,
  translateOrganizationMode,
  translateTopicFallback,
} from "../utils/format";

type SettingsTab = "general" | "smart" | "ai" | "security" | "portability";

interface SettingsViewProps {
  status: AppStatusDto | null;
  config: RulesConfig;
  theme: ThemeMode;
  updateResult: UpdateCheckResult | null;
  checkingUpdates: boolean;
  installingUpdate: boolean;
  onCheckUpdates: (force: boolean) => Promise<void>;
  onInstallUpdate: () => Promise<void>;
  onClearIgnoredUpdate: () => Promise<void>;
  onChangeTheme: (mode: ThemeMode) => void;
  onToggleAutostart: (enabled: boolean) => Promise<void>;
  onSaveConfig: (next: RulesConfig, successTitle: string) => Promise<void>;
  onConfigImported: (config: RulesConfig) => void;
  onNotifySuccess: (title: string, description?: string) => void;
  onNotifyError: (code: string, message: string) => void;
}

const MODE_OPTIONS: Array<{
  id: OrganizationMode;
  title: string;
  desc: string;
}> = [
  {
    id: "manual_rules",
    title: "Solo reglas manuales",
    desc: "Ejecuta únicamente las reglas personalizadas definidas en Reglas.",
  },
  {
    id: "by_category",
    title: "Por categorías",
    desc: "Clasifica documentos, finanzas, estudio, legal, multimedia y código.",
  },
  {
    id: "by_date",
    title: "Por fechas",
    desc: "Agrupa en subcarpetas según fecha de modificación o creación.",
  },
  {
    id: "by_topic_cluster",
    title: "Agrupación por tema",
    desc: "Detecta términos dominantes compartidos (TF-IDF) y agrupa lotes afines.",
  },
  {
    id: "ai_organized",
    title: "Organización con IA",
    desc: "Usa Gemini, OpenAI o endpoint compatible para clasificar y renombrar archivos.",
  },
  {
    id: "combined",
    title: "Modo combinado",
    desc: "Encadena reglas manuales con categorías, fechas, temas o IA.",
  },
];

function parseCsvList(raw: string): string[] {
  return raw
    .split(",")
    .map((item) => item.trim())
    .filter((item) => item.length > 0);
}

export function SettingsView({
  status,
  config,
  theme,
  updateResult,
  checkingUpdates,
  installingUpdate,
  onCheckUpdates,
  onInstallUpdate,
  onClearIgnoredUpdate,
  onChangeTheme,
  onToggleAutostart,
  onSaveConfig,
  onConfigImported,
  onNotifySuccess,
  onNotifyError,
}: SettingsViewProps) {
  const [activeSubTab, setActiveSubTab] = useState<SettingsTab>("general");
  const [busyImportExport, setBusyImportExport] = useState(false);
  const [busyAutostart, setBusyAutostart] = useState(false);
  const [busySave, setBusySave] = useState(false);

  const [orgDraft, setOrgDraft] = useState<OrganizationSettings>(
    config.organization
  );
  const [aiDraft, setAiDraft] = useState<AiSettings>(config.ai);
  const [primaryKeyStatus, setPrimaryKeyStatus] = useState<AiKeyStatusDto | null>(null);
  const [secondaryKeyStatus, setSecondaryKeyStatus] = useState<AiKeyStatusDto | null>(null);
  const [globalExclusionsDraft, setGlobalExclusionsDraft] = useState<
    ExclusionEntry[]
  >(config.global_exclusions);
  const [debounceMsDraft, setDebounceMsDraft] = useState<number>(
    config.debounce_ms
  );
  const [confirmBeforeApplyDraft, setConfirmBeforeApplyDraft] =
    useState<boolean>(config.confirm_before_apply);

  const [newExclKind, setNewExclKind] = useState<ExclusionKind>("glob");
  const [newExclPattern, setNewExclPattern] = useState("");
  const [editingCatId, setEditingCatId] = useState<string | null>(null);

  useEffect(() => {
    setOrgDraft(config.organization);
    setAiDraft(config.ai);
    setGlobalExclusionsDraft(config.global_exclusions);
    setDebounceMsDraft(config.debounce_ms);
    setConfirmBeforeApplyDraft(config.confirm_before_apply);
  }, [config]);

  useEffect(() => {
    let active = true;
    const loadKeys = async () => {
      try {
        const [p, s] = await Promise.all([
          keplerApi.getAiKeyStatus("primary"),
          keplerApi.getAiKeyStatus("secondary"),
        ]);
        if (active) {
          setPrimaryKeyStatus(p);
          setSecondaryKeyStatus(s);
        }
      } catch {
      }
    };
    void loadKeys();
    return () => {
      active = false;
    };
  }, []);

  const handleImport = async () => {
    setBusyImportExport(true);
    try {
      const path = await keplerApi.pickImportJsonFile();
      if (!path) {
        return;
      }
      const imported = await keplerApi.importRulesFromFile(path);
      onConfigImported(imported);
      onNotifySuccess(
        "Configuración importada",
        `Se cargaron ${imported.watched_folders.length} carpetas y ${imported.rules.length} reglas.`
      );
    } catch (err) {
      const ipc = normalizeIpcError(err);
      onNotifyError(ipc.code, ipc.message);
    } finally {
      setBusyImportExport(false);
    }
  };

  const handleExport = async () => {
    setBusyImportExport(true);
    try {
      const path = await keplerApi.pickExportJsonFile();
      if (!path) {
        return;
      }
      await keplerApi.exportRulesToFile(path);
      onNotifySuccess("Configuración exportada", `Archivo guardado en ${path}`);
    } catch (err) {
      const ipc = normalizeIpcError(err);
      onNotifyError(ipc.code, ipc.message);
    } finally {
      setBusyImportExport(false);
    }
  };

  const handleAutostartSwitch = async (enabled: boolean) => {
    setBusyAutostart(true);
    try {
      await onToggleAutostart(enabled);
    } finally {
      setBusyAutostart(false);
    }
  };

  const handleOpenDataDir = async () => {
    try {
      await keplerApi.openDataDir();
    } catch (err) {
      const ipc = normalizeIpcError(err);
      onNotifyError(ipc.code, ipc.message);
    }
  };

  const handleSaveSmartSettings = async () => {
    setBusySave(true);
    try {
      await onSaveConfig(
        {
          ...config,
          organization: orgDraft,
        },
        "Organización inteligente guardada"
      );
    } finally {
      setBusySave(false);
    }
  };

  const handleSaveAiSettings = async () => {
    setBusySave(true);
    try {
      await onSaveConfig(
        {
          ...config,
          ai: aiDraft,
        },
        "Configuración de Modo IA guardada"
      );
    } finally {
      setBusySave(false);
    }
  };

  const handleOpenExternalLink = async (url: string) => {
    try {
      await keplerApi.openExternalUrl(url);
    } catch (err) {
      const ipc = normalizeIpcError(err);
      onNotifyError(ipc.code, ipc.message);
    }
  };

  const handleCopyWhatsapp = async () => {
    try {
      await navigator.clipboard.writeText(EXTERNAL_LINKS.whatsappDisplay);
      onNotifySuccess(
        "Número copiado",
        `${EXTERNAL_LINKS.whatsappDisplay} copiado al portapapeles.`
      );
    } catch {
      onNotifyError(
        "CLIPBOARD_ERROR",
        "No se pudo copiar el número al portapapeles."
      );
    }
  };

  const handleSaveSecuritySettings = async () => {
    setBusySave(true);
    try {
      await onSaveConfig(
        {
          ...config,
          global_exclusions: globalExclusionsDraft,
          organization: {
            ...config.organization,
            max_content_scan_mb: orgDraft.max_content_scan_mb,
          },
          debounce_ms: debounceMsDraft,
          confirm_before_apply: confirmBeforeApplyDraft,
        },
        "Exclusiones y seguridad actualizadas"
      );
    } finally {
      setBusySave(false);
    }
  };

  const handleAddGlobalExclusion = () => {
    const trimmed = newExclPattern.trim();
    if (!trimmed) {
      return;
    }
    const duplicate = globalExclusionsDraft.some(
      (e) =>
        e.kind === newExclKind &&
        e.pattern.toLowerCase() === trimmed.toLowerCase()
    );
    if (duplicate) {
      setNewExclPattern("");
      return;
    }
    setGlobalExclusionsDraft((prev) => [
      ...prev,
      {
        id: crypto.randomUUID(),
        kind: newExclKind,
        pattern: trimmed,
      },
    ]);
    setNewExclPattern("");
  };

  const updateCategory = (
    catId: string,
    patch: Partial<CategoryDefinition>
  ) => {
    setOrgDraft((prev) => ({
      ...prev,
      categories: prev.categories.map((cat) =>
        cat.id === catId ? { ...cat, ...patch } : cat
      ),
    }));
  };

  const TABS: Array<{
    id: SettingsTab;
    label: string;
    icon: typeof Settings2;
  }> = [
    { id: "general", label: "General y Sistema", icon: Settings2 },
    { id: "smart", label: "Organización Inteligente", icon: BrainCircuit },
    { id: "ai", label: "Modo IA", icon: Sparkles },
    { id: "security", label: "Exclusiones y Seguridad", icon: ShieldCheck },
    { id: "portability", label: "Portabilidad", icon: Database },
  ];

  return (
    <div className="space-y-6 max-w-5xl">
      <div>
        <h1 className="text-2xl font-semibold tracking-tight text-slate-900 dark:text-zinc-100">
          Ajustes de KeplerFile
        </h1>
        <p className="mt-1 text-sm text-slate-600 dark:text-zinc-400">
          Preferencias del sistema, inteligencia local de documentos, exclusiones globales y respaldo.
        </p>
      </div>

      <div
        role="tablist"
        aria-label="Secciones de ajustes"
        className="flex flex-wrap gap-1.5 rounded-xl border border-slate-200/90 dark:border-zinc-800 bg-white dark:bg-zinc-900 p-1.5 shadow-2xs"
      >
        {TABS.map((tab) => {
          const Icon = tab.icon;
          const active = activeSubTab === tab.id;
          return (
            <button
              key={tab.id}
              type="button"
              role="tab"
              aria-selected={active}
              onClick={() => setActiveSubTab(tab.id)}
              className={`inline-flex items-center gap-2 rounded-lg px-3.5 py-2 text-xs font-medium transition-colors ${
                active
                  ? "bg-sky-600 text-white shadow-2xs"
                  : "text-slate-600 dark:text-zinc-400 hover:bg-slate-100 dark:hover:bg-zinc-800 hover:text-slate-900 dark:hover:text-zinc-100"
              }`}
            >
              <Icon className="h-3.5 w-3.5" />
              <span>{tab.label}</span>
            </button>
          );
        })}
      </div>

      {activeSubTab === "general" ? (
        <div className="space-y-5">
          <section className="rounded-xl border border-slate-200/90 dark:border-zinc-800 bg-white dark:bg-zinc-900 p-5 shadow-xs space-y-4">
            <div className="flex items-start justify-between gap-4">
              <div className="flex items-start gap-3">
                <div className="rounded-lg bg-sky-50 dark:bg-sky-950/60 p-2 text-sky-600 dark:text-sky-400">
                  <Power className="h-4 w-4" />
                </div>
                <div>
                  <h2 className="text-sm font-semibold text-slate-900 dark:text-zinc-100">
                    Inicio automático con Windows
                  </h2>
                  <p className="mt-0.5 text-xs text-slate-500 dark:text-zinc-400">
                    Arranca directamente en segundo plano (<code>--background</code>) en la bandeja del sistema con mínimo consumo de RAM.
                  </p>
                </div>
              </div>

              <label className="inline-flex items-center gap-2 text-xs font-medium text-slate-700 dark:text-zinc-200 cursor-pointer shrink-0">
                <input
                  type="checkbox"
                  disabled={busyAutostart}
                  checked={status?.autostart_enabled ?? false}
                  onChange={(event) =>
                    void handleAutostartSwitch(event.target.checked)
                  }
                  className="h-4 w-4 rounded border-slate-300 text-sky-600 focus:ring-sky-500"
                />
                <span>
                  {status?.autostart_enabled ? "Habilitado" : "Deshabilitado"}
                </span>
              </label>
            </div>
          </section>

          <section className="rounded-xl border border-slate-200/90 dark:border-zinc-800 bg-white dark:bg-zinc-900 p-5 shadow-xs space-y-3">
            <h2 className="text-sm font-semibold text-slate-900 dark:text-zinc-100">
              Tema visual Fluent Design
            </h2>
            <div className="grid grid-cols-1 sm:grid-cols-3 gap-2.5">
              {(
                [
                  { id: "system", label: "Sistema (Windows)", icon: Monitor },
                  { id: "light", label: "Claro", icon: Sun },
                  { id: "dark", label: "Oscuro", icon: Moon },
                ] as const
              ).map((opt) => {
                const Icon = opt.icon;
                const selected = theme === opt.id;
                return (
                  <button
                    key={opt.id}
                    type="button"
                    onClick={() => onChangeTheme(opt.id)}
                    className={`flex items-center justify-center gap-2 rounded-lg border px-3 py-2.5 text-xs font-medium transition-colors ${
                      selected
                        ? "border-sky-300 bg-sky-50 text-sky-700 dark:border-sky-800 dark:bg-sky-950/60 dark:text-sky-300"
                        : "border-slate-200 dark:border-zinc-700 bg-slate-50 dark:bg-zinc-950 text-slate-700 dark:text-zinc-300 hover:bg-slate-100 dark:hover:bg-zinc-800"
                    }`}
                  >
                    <Icon className="h-4 w-4" />
                    <span>{opt.label}</span>
                  </button>
                );
              })}
            </div>
          </section>

          <section className="rounded-xl border border-slate-200/90 dark:border-zinc-800 bg-white dark:bg-zinc-900 p-5 shadow-xs space-y-4">
            <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-3">
              <div className="flex items-center gap-2">
                <Database className="h-4 w-4 text-sky-600 dark:text-sky-400" />
                <div>
                  <h2 className="text-sm font-semibold text-slate-900 dark:text-zinc-100">
                    Carpeta de datos y bandeja del sistema
                  </h2>
                  <p className="text-xs text-slate-500 dark:text-zinc-400">
                    Al cerrar la ventana, la aplicación permanece en la bandeja del sistema. Usa &quot;Salir completamente&quot; para cerrarla por completo.
                  </p>
                </div>
              </div>

              <button
                type="button"
                onClick={() => void handleOpenDataDir()}
                className="inline-flex items-center gap-2 rounded-lg border border-slate-200 dark:border-zinc-700 bg-white dark:bg-zinc-800 px-3.5 py-2 text-xs font-medium text-slate-700 dark:text-zinc-200 hover:bg-slate-50 dark:hover:bg-zinc-700 transition-colors shrink-0"
              >
                <FolderOpen className="h-3.5 w-3.5 text-sky-600 dark:text-sky-400" />
                <span>Abrir carpeta de datos</span>
              </button>
            </div>

            <dl className="grid grid-cols-1 sm:grid-cols-3 gap-3 text-xs">
              <div className="rounded-lg bg-slate-50 dark:bg-zinc-950/60 border border-slate-200/80 dark:border-zinc-800 p-3">
                <dt className="text-slate-500 dark:text-zinc-400">
                  Carpeta de datos
                </dt>
                <dd className="mt-1 font-mono text-slate-800 dark:text-zinc-200 break-all">
                  {status?.data_dir ?? "%APPDATA%\\KeplerFile"}
                </dd>
              </div>
              <div className="rounded-lg bg-slate-50 dark:bg-zinc-950/60 border border-slate-200/80 dark:border-zinc-800 p-3">
                <dt className="text-slate-500 dark:text-zinc-400">
                  Archivo de reglas
                </dt>
                <dd className="mt-1 font-mono text-slate-800 dark:text-zinc-200 break-all">
                  {status?.rules_path ?? "%APPDATA%\\KeplerFile\\rules.json"}
                </dd>
              </div>
              <div className="rounded-lg bg-slate-50 dark:bg-zinc-950/60 border border-slate-200/80 dark:border-zinc-800 p-3">
                <dt className="text-slate-500 dark:text-zinc-400">
                  Base de datos SQLite
                </dt>
                <dd className="mt-1 font-mono text-slate-800 dark:text-zinc-200 break-all">
                  {status?.history_db_path ??
                    "%APPDATA%\\KeplerFile\\history.db"}
                </dd>
              </div>
            </dl>
          </section>

          <section className="rounded-xl border border-slate-200/90 dark:border-zinc-800 bg-white dark:bg-zinc-900 p-5 shadow-xs space-y-4">
            <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-3">
              <div>
                <h2 className="text-sm font-semibold text-slate-900 dark:text-zinc-100">
                  Actualizaciones de KeplerFile
                </h2>
                <p className="text-xs text-slate-500 dark:text-zinc-400">
                  Versión instalada:{" "}
                  <strong className="font-mono text-slate-800 dark:text-zinc-200">
                    v{updateResult?.current_version ?? APP_VERSION}
                  </strong>
                  {updateResult?.available && updateResult.version
                    ? ` · Nueva versión v${updateResult.version} disponible`
                    : ""}
                </p>
              </div>

              <div className="flex flex-wrap items-center gap-2">
                {config.ignored_update_version ? (
                  <button
                    type="button"
                    disabled={checkingUpdates || installingUpdate}
                    onClick={() => void onClearIgnoredUpdate()}
                    className="inline-flex items-center gap-1.5 rounded-lg border border-amber-200 dark:border-amber-900 bg-amber-50 dark:bg-amber-950/50 px-3 py-2 text-xs font-medium text-amber-800 dark:text-amber-300 hover:bg-amber-100 dark:hover:bg-amber-900/50 disabled:opacity-50 transition-colors"
                  >
                    <RotateCcw className="h-3.5 w-3.5" />
                    <span>
                      Restablecer v{config.ignored_update_version} ignorada
                    </span>
                  </button>
                ) : null}

                {updateResult?.available && updateResult.version ? (
                  <button
                    type="button"
                    disabled={installingUpdate}
                    onClick={() => void onInstallUpdate()}
                    className="inline-flex items-center gap-1.5 rounded-lg bg-emerald-600 hover:bg-emerald-700 px-3.5 py-2 text-xs font-medium text-white shadow-xs disabled:opacity-50 transition-colors"
                  >
                    <Download className="h-3.5 w-3.5" />
                    <span>
                      {installingUpdate
                        ? "Instalando..."
                        : `Actualizar a v${updateResult.version}`}
                    </span>
                  </button>
                ) : null}

                <button
                  type="button"
                  disabled={checkingUpdates || installingUpdate}
                  onClick={() => void onCheckUpdates(true)}
                  className="inline-flex items-center gap-1.5 rounded-lg bg-sky-600 hover:bg-sky-700 px-3.5 py-2 text-xs font-medium text-white shadow-xs disabled:opacity-50 transition-colors"
                >
                  <RefreshCw
                    className={`h-3.5 w-3.5 ${checkingUpdates ? "animate-spin" : ""}`}
                  />
                  <span>
                    {checkingUpdates
                      ? "Buscando..."
                      : "Buscar actualizaciones"}
                  </span>
                </button>
              </div>
            </div>
          </section>

          <section className="rounded-xl border border-slate-200/90 dark:border-zinc-800 bg-white dark:bg-zinc-900 p-5 shadow-xs space-y-4">
            <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-3">
              <div className="flex items-start gap-3">
                <div className="rounded-lg bg-indigo-50 dark:bg-indigo-950/60 p-2 text-indigo-600 dark:text-indigo-400">
                  <HeartHandshake className="h-4 w-4" />
                </div>
                <div>
                  <h2 className="text-sm font-semibold text-slate-900 dark:text-zinc-100">
                    Créditos y Contacto
                  </h2>
                  <p className="text-xs text-slate-500 dark:text-zinc-400">
                    KeplerFile — Software de código abierto para Windows · v{APP_VERSION}
                  </p>
                </div>
              </div>

              <span className="inline-flex items-center rounded-md border border-slate-200 dark:border-zinc-700 bg-slate-50 dark:bg-zinc-800 px-2.5 py-1 text-[11px] font-medium text-slate-700 dark:text-zinc-300 self-start sm:self-center">
                Autor: Luis Fernando Guzmán Niño (LuferOS)
              </span>
            </div>

            <div className="grid grid-cols-1 md:grid-cols-2 gap-3 text-xs">
              <div className="rounded-lg border border-slate-200/80 dark:border-zinc-800 bg-slate-50/70 dark:bg-zinc-950/50 p-3.5 space-y-2.5">
                <div className="flex items-center justify-between gap-2">
                  <span className="inline-flex items-center gap-1.5 font-semibold text-slate-900 dark:text-zinc-100">
                    <Code2 className="h-4 w-4 text-slate-700 dark:text-zinc-300" />
                    <span>GitHub oficial</span>
                  </span>
                  <button
                    type="button"
                    onClick={() =>
                      void handleOpenExternalLink(EXTERNAL_LINKS.githubProfile)
                    }
                    className="inline-flex items-center gap-1 font-mono text-sky-700 dark:text-sky-400 hover:underline"
                  >
                    <span>@LuferOS</span>
                    <ExternalLink className="h-3 w-3" />
                  </button>
                </div>

                <div className="flex flex-wrap gap-2 pt-1">
                  <button
                    type="button"
                    onClick={() =>
                      void handleOpenExternalLink(EXTERNAL_LINKS.githubRepo)
                    }
                    className="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 dark:border-zinc-700 bg-white dark:bg-zinc-900 px-3 py-1.5 font-medium text-slate-700 dark:text-zinc-200 hover:bg-slate-100 dark:hover:bg-zinc-800 transition-colors"
                  >
                    <GitBranch className="h-3.5 w-3.5" />
                    <span>Repositorio KeplerFile</span>
                  </button>

                  <button
                    type="button"
                    onClick={() =>
                      void handleOpenExternalLink(EXTERNAL_LINKS.githubIssues)
                    }
                    className="inline-flex items-center gap-1.5 rounded-lg border border-amber-200 dark:border-amber-900 bg-amber-50 dark:bg-amber-950/50 px-3 py-1.5 font-medium text-amber-800 dark:text-amber-300 hover:bg-amber-100 dark:hover:bg-amber-900/50 transition-colors"
                  >
                    <Bug className="h-3.5 w-3.5" />
                    <span>Reportar un problema (Issues)</span>
                  </button>
                </div>
              </div>

              <div className="rounded-lg border border-slate-200/80 dark:border-zinc-800 bg-slate-50/70 dark:bg-zinc-950/50 p-3.5 space-y-2.5">
                <div className="flex items-center justify-between gap-2">
                  <span className="inline-flex items-center gap-1.5 font-semibold text-slate-900 dark:text-zinc-100">
                    <MessageCircle className="h-4 w-4 text-emerald-600 dark:text-emerald-400" />
                    <span>Contacto directo por WhatsApp</span>
                  </span>
                  <span className="font-mono font-semibold text-slate-800 dark:text-zinc-200">
                    {EXTERNAL_LINKS.whatsappDisplay}
                  </span>
                </div>

                <div className="flex flex-wrap gap-2 pt-1">
                  <button
                    type="button"
                    onClick={() =>
                      void handleOpenExternalLink(EXTERNAL_LINKS.whatsappUrl)
                    }
                    className="inline-flex items-center gap-1.5 rounded-lg bg-emerald-600 hover:bg-emerald-700 px-3 py-1.5 font-medium text-white shadow-2xs transition-colors"
                  >
                    <MessageCircle className="h-3.5 w-3.5" />
                    <span>Abrir chat</span>
                    <ExternalLink className="h-3 w-3" />
                  </button>

                  <button
                    type="button"
                    onClick={() => void handleCopyWhatsapp()}
                    className="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 dark:border-zinc-700 bg-white dark:bg-zinc-900 px-3 py-1.5 font-medium text-slate-700 dark:text-zinc-200 hover:bg-slate-100 dark:hover:bg-zinc-800 transition-colors"
                  >
                    <Copy className="h-3.5 w-3.5" />
                    <span>Copiar número</span>
                  </button>
                </div>
              </div>
            </div>
          </section>
        </div>
      ) : null}

      {activeSubTab === "smart" ? (
        <div className="space-y-5">
          <section className="rounded-xl border border-slate-200/90 dark:border-zinc-800 bg-white dark:bg-zinc-900 p-5 shadow-xs space-y-4">
            <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-3">
              <div>
                <h2 className="text-sm font-semibold text-slate-900 dark:text-zinc-100">
                  Estrategia global de organización
                </h2>
                <p className="text-xs text-slate-500 dark:text-zinc-400">
                  Aplica a todas las carpetas que no definan un modo local propio.
                </p>
              </div>

              <button
                type="button"
                disabled={busySave}
                onClick={() => void handleSaveSmartSettings()}
                className="inline-flex items-center gap-2 rounded-lg bg-sky-600 hover:bg-sky-700 px-4 py-2 text-xs font-medium text-white shadow-xs disabled:opacity-50 transition-colors shrink-0"
              >
                <Save className="h-3.5 w-3.5" />
                <span>Guardar ajustes inteligentes</span>
              </button>
            </div>

            <div className="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-2.5">
              {MODE_OPTIONS.map((opt) => {
                const selected = orgDraft.mode === opt.id;
                return (
                  <button
                    key={opt.id}
                    type="button"
                    onClick={() =>
                      setOrgDraft((prev) => ({ ...prev, mode: opt.id }))
                    }
                    className={`rounded-xl border p-3 text-left transition-all ${
                      selected
                        ? "border-sky-400 bg-sky-50/90 dark:border-sky-700 dark:bg-sky-950/60 shadow-2xs"
                        : "border-slate-200 dark:border-zinc-800 bg-slate-50/60 dark:bg-zinc-950/40 hover:bg-slate-100 dark:hover:bg-zinc-800/60"
                    }`}
                  >
                    <div className="flex items-center justify-between gap-2">
                      <span className="text-xs font-semibold text-slate-900 dark:text-zinc-100">
                        {opt.title}
                      </span>
                      {selected ? (
                        <Check className="h-3.5 w-3.5 text-sky-600 dark:text-sky-400 shrink-0" />
                      ) : null}
                    </div>
                    <p className="mt-1.5 text-[11px] leading-relaxed text-slate-600 dark:text-zinc-400">
                      {opt.desc}
                    </p>
                  </button>
                );
              })}
            </div>

            <div className="grid grid-cols-1 md:grid-cols-2 gap-4 pt-2">
              <label className="flex items-start gap-3 rounded-lg border border-slate-200/80 dark:border-zinc-800 bg-slate-50/70 dark:bg-zinc-950/40 p-3.5 cursor-pointer">
                <input
                  type="checkbox"
                  checked={orgDraft.enable_content_scan}
                  onChange={(event) =>
                    setOrgDraft((prev) => ({
                      ...prev,
                      enable_content_scan: event.target.checked,
                    }))
                  }
                  className="mt-0.5 h-4 w-4 rounded border-slate-300 text-sky-600 focus:ring-sky-500"
                />
                <div>
                  <span className="block text-xs font-semibold text-slate-900 dark:text-zinc-100">
                    Activar lectura interna de documentos
                  </span>
                  <span className="mt-0.5 block text-[11px] text-slate-500 dark:text-zinc-400">
                    Analiza texto local de .txt, .md, .csv, .json, .xml, .log, .docx y .pdf (máximo 64 KB por vista previa, 100% offline).
                  </span>
                </div>
              </label>

              {orgDraft.mode === "combined" ? (
                <label className="block space-y-1.5 rounded-lg border border-slate-200/80 dark:border-zinc-800 bg-slate-50/70 dark:bg-zinc-950/40 p-3.5 text-xs">
                  <span className="font-semibold text-slate-900 dark:text-zinc-100">
                    Flujo combinado
                  </span>
                  <select
                    value={orgDraft.combined_pipeline}
                    onChange={(event) =>
                      setOrgDraft((prev) => ({
                        ...prev,
                        combined_pipeline: event.target
                          .value as CombinedPipeline,
                      }))
                    }
                    className="w-full rounded-lg border border-slate-200 dark:border-zinc-700 bg-white dark:bg-zinc-900 px-3 py-1.5 text-xs text-slate-800 dark:text-zinc-200"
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
                    ).map((pipe) => (
                      <option key={pipe} value={pipe}>
                        {translateCombinedPipeline(pipe)}
                      </option>
                    ))}
                  </select>
                </label>
              ) : (
                <div className="rounded-lg border border-slate-200/80 dark:border-zinc-800 bg-slate-50/70 dark:bg-zinc-950/40 p-3.5 text-xs text-slate-600 dark:text-zinc-400 flex items-center">
                  Modo activo:{" "}
                  <strong className="ml-1 text-slate-900 dark:text-zinc-100">
                    {translateOrganizationMode(orgDraft.mode)}
                  </strong>
                </div>
              )}
            </div>

            {(orgDraft.mode === "ai_organized" ||
              (orgDraft.mode === "combined" &&
                orgDraft.combined_pipeline === "manual_then_ai")) &&
            !config.ai.enabled ? (
              <div className="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-amber-200 dark:border-amber-900 bg-amber-50/80 dark:bg-amber-950/50 px-3.5 py-2.5 text-xs text-amber-900 dark:text-amber-200">
                <span>
                  El modo IA está seleccionado, pero el motor de IA aún no está activado ni configurado.
                </span>
                <button
                  type="button"
                  onClick={() => setActiveSubTab("ai")}
                  className="rounded-lg bg-amber-600 hover:bg-amber-700 px-3 py-1 font-medium text-white transition-colors"
                >
                  Ir a Modo IA →
                </button>
              </div>
            ) : null}

            <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-3 pt-1">
              <label className="block space-y-1 text-xs">
                <span className="font-medium text-slate-700 dark:text-zinc-300">
                  Criterio de fecha
                </span>
                <select
                  value={orgDraft.date_criterion}
                  onChange={(event) =>
                    setOrgDraft((prev) => ({
                      ...prev,
                      date_criterion: event.target.value as DateCriterion,
                    }))
                  }
                  className="w-full rounded-lg border border-slate-200 dark:border-zinc-700 bg-slate-50 dark:bg-zinc-950 px-2.5 py-2 text-xs text-slate-800 dark:text-zinc-200"
                >
                  {(["modified", "created"] as DateCriterion[]).map((c) => (
                    <option key={c} value={c}>
                      {translateDateCriterion(c)}
                    </option>
                  ))}
                </select>
              </label>

              <label className="block space-y-1 text-xs">
                <span className="font-medium text-slate-700 dark:text-zinc-300">
                  Formato de carpetas de fecha
                </span>
                <select
                  value={orgDraft.date_format}
                  onChange={(event) =>
                    setOrgDraft((prev) => ({
                      ...prev,
                      date_format: event.target.value as DateFormatOption,
                    }))
                  }
                  className="w-full rounded-lg border border-slate-200 dark:border-zinc-700 bg-slate-50 dark:bg-zinc-950 px-2.5 py-2 text-xs text-slate-800 dark:text-zinc-200"
                >
                  {(
                    [
                      "YYYY",
                      "YYYY-MM",
                      "YYYY/MM",
                      "YYYY/MM/DD",
                    ] as DateFormatOption[]
                  ).map((f) => (
                    <option key={f} value={f}>
                      {translateDateFormat(f)}
                    </option>
                  ))}
                </select>
              </label>

              <label className="block space-y-1 text-xs">
                <span className="font-medium text-slate-700 dark:text-zinc-300">
                  Mínimo de archivos por tema (2–10)
                </span>
                <input
                  type="number"
                  min={2}
                  max={10}
                  value={orgDraft.min_topic_group_size}
                  onChange={(event) => {
                    const n = Number(event.target.value);
                    if (Number.isInteger(n) && n >= 2 && n <= 10) {
                      setOrgDraft((prev) => ({
                        ...prev,
                        min_topic_group_size: n,
                      }));
                    }
                  }}
                  className="w-full rounded-lg border border-slate-200 dark:border-zinc-700 bg-slate-50 dark:bg-zinc-950 px-2.5 py-2 text-xs text-slate-900 dark:text-zinc-100"
                />
              </label>

              <label className="block space-y-1 text-xs">
                <span className="font-medium text-slate-700 dark:text-zinc-300">
                  Respaldo si no alcanza tema
                </span>
                <select
                  value={orgDraft.topic_fallback}
                  onChange={(event) =>
                    setOrgDraft((prev) => ({
                      ...prev,
                      topic_fallback: event.target
                        .value as TopicFallbackStrategy,
                    }))
                  }
                  className="w-full rounded-lg border border-slate-200 dark:border-zinc-700 bg-slate-50 dark:bg-zinc-950 px-2.5 py-2 text-xs text-slate-800 dark:text-zinc-200"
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
            </div>
          </section>

          <section className="rounded-xl border border-slate-200/90 dark:border-zinc-800 bg-white dark:bg-zinc-900 p-5 shadow-xs space-y-3">
            <div>
              <h2 className="text-sm font-semibold text-slate-900 dark:text-zinc-100">
                Editor rápido de categorías y palabras clave ({orgDraft.categories.length})
              </h2>
              <p className="text-xs text-slate-500 dark:text-zinc-400">
                Personaliza el nombre de subcarpeta destino, extensiones y palabras clave que se buscan en nombre y texto interno.
              </p>
            </div>

            <div className="divide-y divide-slate-200/75 dark:divide-zinc-800 border border-slate-200/80 dark:border-zinc-800 rounded-lg overflow-hidden">
              {orgDraft.categories.map((cat) => {
                const isEditing = editingCatId === cat.id;
                return (
                  <div
                    key={cat.id}
                    className="p-3 bg-white dark:bg-zinc-900 space-y-2.5"
                  >
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <label className="inline-flex items-center gap-2.5 text-xs font-semibold text-slate-900 dark:text-zinc-100 cursor-pointer">
                        <input
                          type="checkbox"
                          checked={cat.enabled}
                          onChange={(event) =>
                            updateCategory(cat.id, {
                              enabled: event.target.checked,
                            })
                          }
                          className="h-4 w-4 rounded border-slate-300 text-sky-600 focus:ring-sky-500"
                        />
                        <span>{cat.name}</span>
                        <span className="font-mono text-[11px] font-normal text-slate-500 dark:text-zinc-400">
                          → {cat.folder_name}
                        </span>
                      </label>

                      <div className="flex items-center gap-2">
                        <span className="text-[11px] text-slate-500 dark:text-zinc-400">
                          {cat.extensions.length} ext · {cat.keywords.length} palabras clave
                        </span>
                        <button
                          type="button"
                          onClick={() =>
                            setEditingCatId(isEditing ? null : cat.id)
                          }
                          className="rounded-lg border border-slate-200 dark:border-zinc-700 bg-slate-50 dark:bg-zinc-800 px-2.5 py-1 text-[11px] font-medium text-slate-700 dark:text-zinc-200 hover:bg-slate-100 dark:hover:bg-zinc-700"
                        >
                          {isEditing ? "Cerrar" : "Editar"}
                        </button>
                      </div>
                    </div>

                    {isEditing ? (
                      <div className="grid grid-cols-1 md:grid-cols-3 gap-3 pt-1">
                        <label className="block space-y-1 text-xs">
                          <span className="font-medium text-slate-700 dark:text-zinc-300">
                            Subcarpeta destino
                          </span>
                          <input
                            type="text"
                            value={cat.folder_name}
                            onChange={(event) =>
                              updateCategory(cat.id, {
                                folder_name: event.target.value,
                              })
                            }
                            className="w-full rounded-lg border border-slate-200 dark:border-zinc-700 bg-slate-50 dark:bg-zinc-950 px-2.5 py-1.5 text-xs text-slate-900 dark:text-zinc-100"
                          />
                        </label>

                        <label className="block space-y-1 text-xs">
                          <span className="font-medium text-slate-700 dark:text-zinc-300">
                            Extensiones (separadas por coma)
                          </span>
                          <input
                            type="text"
                            defaultValue={cat.extensions.join(", ")}
                            onBlur={(event) =>
                              updateCategory(cat.id, {
                                extensions: parseCsvList(event.target.value),
                              })
                            }
                            placeholder="pdf, docx, txt"
                            className="w-full rounded-lg border border-slate-200 dark:border-zinc-700 bg-slate-50 dark:bg-zinc-950 px-2.5 py-1.5 font-mono text-xs text-slate-900 dark:text-zinc-100"
                          />
                        </label>

                        <label className="block space-y-1 text-xs">
                          <span className="font-medium text-slate-700 dark:text-zinc-300">
                            Palabras clave (separadas por coma)
                          </span>
                          <input
                            type="text"
                            defaultValue={cat.keywords.join(", ")}
                            onBlur={(event) =>
                              updateCategory(cat.id, {
                                keywords: parseCsvList(event.target.value),
                              })
                            }
                            placeholder="factura, recibo, pago"
                            className="w-full rounded-lg border border-slate-200 dark:border-zinc-700 bg-slate-50 dark:bg-zinc-950 px-2.5 py-1.5 text-xs text-slate-900 dark:text-zinc-100"
                          />
                        </label>
                      </div>
                    ) : null}
                  </div>
                );
              })}
            </div>
          </section>
        </div>
      ) : null}

      {activeSubTab === "ai" ? (
        <div className="space-y-5">
          <div className="flex items-start gap-3 rounded-xl border border-sky-200 dark:border-sky-900/70 bg-sky-50/85 dark:bg-sky-950/45 p-4 text-xs text-sky-900 dark:text-sky-200">
            <ShieldCheck className="h-4 w-4 shrink-0 mt-0.5 text-sky-600 dark:text-sky-400" />
            <div className="space-y-1 leading-relaxed">
              <p className="font-semibold">
                Transparencia de privacidad y uso de claves BYOK
              </p>
              <p>
                De forma predeterminada solo se envían nombres, extensión y tamaño de archivos{" "}
                <strong>no excluidos</strong>. Los extractos de documentos únicamente salen si activas la lectura interna para IA, truncados al límite configurado. Tus claves API se guardan cifradas en{" "}
                <strong>Windows Credential Manager</strong> y nunca en <code>rules.json</code> ni <code>history.db</code>.
              </p>
            </div>
          </div>

          <section className="rounded-xl border border-slate-200/90 dark:border-zinc-800 bg-white dark:bg-zinc-900 p-5 shadow-xs space-y-4">
            <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-3">
              <label className="inline-flex items-center gap-3 cursor-pointer">
                <input
                  type="checkbox"
                  checked={aiDraft.enabled}
                  onChange={(event) =>
                    setAiDraft((prev) => ({
                      ...prev,
                      enabled: event.target.checked,
                    }))
                  }
                  className="h-4 w-4 rounded border-slate-300 text-sky-600 focus:ring-sky-500"
                />
                <div>
                  <span className="block text-sm font-semibold text-slate-900 dark:text-zinc-100">
                    Habilitar organización con IA (BYOK)
                  </span>
                  <span className="block text-xs text-slate-500 dark:text-zinc-400">
                    Compatible con Google Gemini, OpenAI, Ollama local y endpoints OpenAI-compatibles.
                  </span>
                </div>
              </label>

              <button
                type="button"
                disabled={busySave}
                onClick={() => void handleSaveAiSettings()}
                className="inline-flex items-center gap-2 rounded-lg bg-sky-600 hover:bg-sky-700 px-4 py-2 text-xs font-medium text-white shadow-xs disabled:opacity-50 transition-colors shrink-0"
              >
                <Save className="h-3.5 w-3.5" />
                <span>Guardar ajustes de IA</span>
              </button>
            </div>

            <div className="grid grid-cols-1 md:grid-cols-2 gap-3 pt-1">
              {(
                [
                  {
                    id: "single_stage",
                    title: "1 etapa (Rápido y económico)",
                    desc: "Un único modelo analiza el lote y decide subcarpeta, nombre opcional y motivo en una sola llamada.",
                  },
                  {
                    id: "dual_stage",
                    title: "2 IAs encadenadas (IA Analista + IA Organizadora)",
                    desc: "IA 1 extrae resúmenes individuales; IA 2 organiza todo el lote coherente reutilizando subcarpetas existentes.",
                  },
                ] as const
              ).map((opt) => {
                const selected = aiDraft.pipeline_mode === opt.id;
                return (
                  <button
                    key={opt.id}
                    type="button"
                    onClick={() =>
                      setAiDraft((prev) => ({
                        ...prev,
                        pipeline_mode: opt.id,
                        secondary_provider:
                          opt.id === "dual_stage" && !prev.secondary_provider
                            ? defaultAiProviderForKind("gemini")
                            : prev.secondary_provider,
                      }))
                    }
                    className={`rounded-xl border p-3.5 text-left transition-all ${
                      selected
                        ? "border-sky-400 bg-sky-50/90 dark:border-sky-700 dark:bg-sky-950/60 shadow-2xs"
                        : "border-slate-200 dark:border-zinc-800 bg-slate-50/60 dark:bg-zinc-950/40 hover:bg-slate-100 dark:hover:bg-zinc-800/60"
                    }`}
                  >
                    <div className="flex items-center justify-between gap-2">
                      <span className="text-xs font-semibold text-slate-900 dark:text-zinc-100">
                        {opt.title}
                      </span>
                      {selected ? (
                        <Check className="h-3.5 w-3.5 text-sky-600 dark:text-sky-400 shrink-0" />
                      ) : null}
                    </div>
                    <p className="mt-1 text-[11px] leading-relaxed text-slate-600 dark:text-zinc-400">
                      {opt.desc}
                    </p>
                  </button>
                );
              })}
            </div>
          </section>

          <AiProviderCard
            title={
              aiDraft.pipeline_mode === "dual_stage"
                ? "IA 1 — Analista de documentos"
                : "IA Principal — Clasificación y organización"
            }
            subtitle={
              aiDraft.pipeline_mode === "dual_stage"
                ? "Lee archivos o nombres y genera resúmenes estructurados (ideal para modelos locales rápidos o económicos)."
                : "Procesa nombres o extractos y devuelve directamente las subcarpetas propuestas."
            }
            slot="primary"
            provider={aiDraft.primary_provider}
            aiDraft={aiDraft}
            keyStatus={primaryKeyStatus}
            onChangeProvider={(nextProvider: AiProviderConfig) =>
              setAiDraft((prev) => ({
                ...prev,
                primary_provider: nextProvider,
              }))
            }
            onKeyStatusUpdated={setPrimaryKeyStatus}
            onNotifySuccess={onNotifySuccess}
            onNotifyError={onNotifyError}
          />

          {aiDraft.pipeline_mode === "dual_stage" ? (
            <AiProviderCard
              title="IA 2 — Organizadora estratégica"
              subtitle="Recibe únicamente los resúmenes de la IA 1 junto con las subcarpetas actuales para agrupar el lote."
              slot="secondary"
              provider={
                aiDraft.secondary_provider ?? defaultAiProviderForKind("gemini")
              }
              aiDraft={aiDraft}
              keyStatus={secondaryKeyStatus}
              onChangeProvider={(nextProvider: AiProviderConfig) =>
                setAiDraft((prev) => ({
                  ...prev,
                  secondary_provider: nextProvider,
                }))
              }
              onKeyStatusUpdated={setSecondaryKeyStatus}
              onNotifySuccess={onNotifySuccess}
              onNotifyError={onNotifyError}
            />
          ) : null}

          <section className="rounded-xl border border-slate-200/90 dark:border-zinc-800 bg-white dark:bg-zinc-900 p-5 shadow-xs space-y-4">
            <h3 className="text-sm font-semibold text-slate-900 dark:text-zinc-100">
              Límites de contexto, costo y ejecución automática
            </h3>

            <div className="grid grid-cols-1 md:grid-cols-2 gap-3.5">
              <label className="flex items-start gap-3 rounded-lg border border-slate-200/80 dark:border-zinc-800 bg-slate-50/70 dark:bg-zinc-950/40 p-3.5 cursor-pointer">
                <input
                  type="checkbox"
                  checked={aiDraft.send_document_content}
                  onChange={(event) =>
                    setAiDraft((prev) => ({
                      ...prev,
                      send_document_content: event.target.checked,
                    }))
                  }
                  className="mt-0.5 h-4 w-4 rounded border-slate-300 text-sky-600 focus:ring-sky-500"
                />
                <div>
                  <span className="block text-xs font-semibold text-slate-900 dark:text-zinc-100">
                    Enviar lectura interna de documentos a la IA
                  </span>
                  <span className="mt-0.5 block text-[11px] text-slate-500 dark:text-zinc-400">
                    Si está desactivado, solo se envían nombres, extensión y tamaño. Si está activo, incluye extractos truncados de .txt, .md, .docx y .pdf.
                  </span>
                </div>
              </label>

              <div className="space-y-2 rounded-lg border border-amber-200/90 dark:border-amber-900/70 bg-amber-50/70 dark:bg-amber-950/40 p-3.5">
                <label className="flex items-start gap-3 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={aiDraft.allow_auto_watcher_ai}
                    onChange={(event) =>
                      setAiDraft((prev) => ({
                        ...prev,
                        allow_auto_watcher_ai: event.target.checked,
                      }))
                    }
                    className="mt-0.5 h-4 w-4 rounded border-amber-400 text-amber-600 focus:ring-amber-500"
                  />
                  <div>
                    <span className="block text-xs font-semibold text-amber-950 dark:text-amber-200">
                      Permitir uso automático desde el vigilante en segundo plano
                    </span>
                    <span className="mt-0.5 flex items-start gap-1.5 text-[11px] text-amber-800 dark:text-amber-300">
                      <AlertTriangle className="h-3.5 w-3.5 shrink-0 mt-0.5" />
                      <span>
                        Aviso de costo: al activarlo, cada archivo nuevo detectado consumirá cuota/tokens de tu API automáticamente (si está apagado, la IA solo corre al usar Simular o Ejecutar).
                      </span>
                    </span>
                  </div>
                </label>
              </div>
            </div>

            <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
              <label className="block space-y-1 text-xs">
                <span className="font-medium text-slate-700 dark:text-zinc-300">
                  Máx. caracteres por archivo (200–16000)
                </span>
                <input
                  type="number"
                  min={200}
                  max={16000}
                  step={100}
                  value={aiDraft.max_chars_per_file}
                  onChange={(event) => {
                    const n = Number(event.target.value);
                    if (Number.isInteger(n) && n >= 200 && n <= 16000) {
                      setAiDraft((prev) => ({
                        ...prev,
                        max_chars_per_file: n,
                      }));
                    }
                  }}
                  className="w-full rounded-lg border border-slate-200 dark:border-zinc-700 bg-slate-50 dark:bg-zinc-950 px-3 py-2 text-xs text-slate-900 dark:text-zinc-100"
                />
              </label>

              <label className="block space-y-1 text-xs">
                <span className="font-medium text-slate-700 dark:text-zinc-300">
                  Máx. archivos por lote (1–60)
                </span>
                <input
                  type="number"
                  min={1}
                  max={60}
                  value={aiDraft.max_files_per_batch}
                  onChange={(event) => {
                    const n = Number(event.target.value);
                    if (Number.isInteger(n) && n >= 1 && n <= 60) {
                      setAiDraft((prev) => ({
                        ...prev,
                        max_files_per_batch: n,
                      }));
                    }
                  }}
                  className="w-full rounded-lg border border-slate-200 dark:border-zinc-700 bg-slate-50 dark:bg-zinc-950 px-3 py-2 text-xs text-slate-900 dark:text-zinc-100"
                />
              </label>

              <label className="block space-y-1 text-xs">
                <span className="font-medium text-slate-700 dark:text-zinc-300">
                  Timeout por llamada en segundos (5–180)
                </span>
                <input
                  type="number"
                  min={5}
                  max={180}
                  value={aiDraft.timeout_secs}
                  onChange={(event) => {
                    const n = Number(event.target.value);
                    if (Number.isInteger(n) && n >= 5 && n <= 180) {
                      setAiDraft((prev) => ({
                        ...prev,
                        timeout_secs: n,
                      }));
                    }
                  }}
                  className="w-full rounded-lg border border-slate-200 dark:border-zinc-700 bg-slate-50 dark:bg-zinc-950 px-3 py-2 text-xs text-slate-900 dark:text-zinc-100"
                />
              </label>
            </div>
          </section>
        </div>
      ) : null}

      {activeSubTab === "security" ? (
        <div className="space-y-5">
          <section className="rounded-xl border border-slate-200/90 dark:border-zinc-800 bg-white dark:bg-zinc-900 p-5 shadow-xs space-y-4">
            <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-3">
              <div>
                <h2 className="text-sm font-semibold text-slate-900 dark:text-zinc-100">
                  Exclusiones globales y barreras operativas
                </h2>
                <p className="text-xs text-slate-500 dark:text-zinc-400">
                  Patrones ignorados en todas las carpetas vigiladas y límites de lectura/anti-rebote.
                </p>
              </div>

              <button
                type="button"
                disabled={busySave}
                onClick={() => void handleSaveSecuritySettings()}
                className="inline-flex items-center gap-2 rounded-lg bg-sky-600 hover:bg-sky-700 px-4 py-2 text-xs font-medium text-white shadow-xs disabled:opacity-50 transition-colors shrink-0"
              >
                <Save className="h-3.5 w-3.5" />
                <span>Guardar seguridad y exclusiones</span>
              </button>
            </div>

            <div className="grid grid-cols-1 md:grid-cols-3 gap-4">
              <label className="block space-y-1 text-xs">
                <span className="font-medium text-slate-700 dark:text-zinc-300">
                  Límite de lectura interna (MB)
                </span>
                <input
                  type="number"
                  min={1}
                  max={512}
                  value={orgDraft.max_content_scan_mb}
                  onChange={(event) => {
                    const n = Number(event.target.value);
                    if (Number.isInteger(n) && n >= 1 && n <= 512) {
                      setOrgDraft((prev) => ({
                        ...prev,
                        max_content_scan_mb: n,
                      }));
                    }
                  }}
                  className="w-full rounded-lg border border-slate-200 dark:border-zinc-700 bg-slate-50 dark:bg-zinc-950 px-3 py-2 text-xs text-slate-900 dark:text-zinc-100"
                />
                <span className="block text-[11px] text-slate-500 dark:text-zinc-400">
                  Archivos más grandes omiten lectura interna (defecto: 15 MB).
                </span>
              </label>

              <label className="block space-y-1 text-xs">
                <span className="font-medium text-slate-700 dark:text-zinc-300">
                  Anti-rebote del watcher (ms)
                </span>
                <input
                  type="number"
                  min={50}
                  max={30000}
                  step={50}
                  value={debounceMsDraft}
                  onChange={(event) => {
                    const n = Number(event.target.value);
                    if (Number.isInteger(n) && n >= 50 && n <= 30000) {
                      setDebounceMsDraft(n);
                    }
                  }}
                  className="w-full rounded-lg border border-slate-200 dark:border-zinc-700 bg-slate-50 dark:bg-zinc-950 px-3 py-2 text-xs text-slate-900 dark:text-zinc-100"
                />
                <span className="block text-[11px] text-slate-500 dark:text-zinc-400">
                  Espera tras detectar cambios antes de organizar (50–30000 ms).
                </span>
              </label>

              <label className="flex items-start gap-2.5 rounded-lg border border-slate-200/80 dark:border-zinc-800 bg-slate-50/70 dark:bg-zinc-950/40 p-3 cursor-pointer">
                <input
                  type="checkbox"
                  checked={confirmBeforeApplyDraft}
                  onChange={(event) =>
                    setConfirmBeforeApplyDraft(event.target.checked)
                  }
                  className="mt-0.5 h-4 w-4 rounded border-slate-300 text-sky-600 focus:ring-sky-500"
                />
                <div>
                  <span className="block text-xs font-semibold text-slate-900 dark:text-zinc-100">
                    Confirmación previa
                  </span>
                  <span className="block text-[11px] text-slate-500 dark:text-zinc-400">
                    Mostrar diálogo de confirmación al ejecutar cambios manuales.
                  </span>
                </div>
              </label>
            </div>

            <div className="space-y-3 pt-2 border-t border-slate-200/80 dark:border-zinc-800">
              <h3 className="text-xs font-semibold uppercase tracking-wide text-slate-700 dark:text-zinc-300">
                Lista global de exclusiones ({globalExclusionsDraft.length})
              </h3>

              <div className="flex flex-wrap items-center gap-2">
                <select
                  value={newExclKind}
                  onChange={(event) =>
                    setNewExclKind(event.target.value as ExclusionKind)
                  }
                  aria-label="Tipo de exclusión global"
                  className="rounded-lg border border-slate-200 dark:border-zinc-700 bg-slate-50 dark:bg-zinc-950 px-3 py-2 text-xs text-slate-800 dark:text-zinc-200"
                >
                  <option value="glob">Patrón glob</option>
                  <option value="file">Archivo</option>
                  <option value="directory">Subcarpeta</option>
                </select>

                <input
                  type="text"
                  value={newExclPattern}
                  onChange={(event) => setNewExclPattern(event.target.value)}
                  onKeyDown={(event) => {
                    if (event.key === "Enter") {
                      event.preventDefault();
                      handleAddGlobalExclusion();
                    }
                  }}
                  placeholder="Ej: *.bak, ~$*, node_modules, desktop.ini"
                  className="flex-1 min-w-56 rounded-lg border border-slate-200 dark:border-zinc-700 bg-slate-50 dark:bg-zinc-950 px-3 py-2 text-xs font-mono text-slate-900 dark:text-zinc-100"
                />

                <button
                  type="button"
                  onClick={handleAddGlobalExclusion}
                  className="inline-flex items-center gap-1.5 rounded-lg bg-slate-800 hover:bg-slate-900 dark:bg-zinc-700 dark:hover:bg-zinc-600 px-3.5 py-2 text-xs font-medium text-white transition-colors"
                >
                  <Plus className="h-3.5 w-3.5" />
                  <span>Agregar</span>
                </button>
              </div>

              {globalExclusionsDraft.length === 0 ? (
                <p className="text-xs text-slate-500 dark:text-zinc-400 italic">
                  Sin exclusiones globales añadidas. Recuerda pulsar &quot;Guardar seguridad y exclusiones&quot; tras editar.
                </p>
              ) : (
                <div className="flex flex-wrap gap-2">
                  {globalExclusionsDraft.map((item) => (
                    <div
                      key={item.id}
                      className="inline-flex items-center gap-2 rounded-lg border border-slate-200 dark:border-zinc-700 bg-slate-50 dark:bg-zinc-950 px-2.5 py-1.5 text-xs"
                    >
                      <ExclusionKindBadge kind={item.kind} />
                      <span className="font-mono text-slate-800 dark:text-zinc-200">
                        {item.pattern}
                      </span>
                      <button
                        type="button"
                        onClick={() =>
                          setGlobalExclusionsDraft((prev) =>
                            prev.filter((e) => e.id !== item.id)
                          )
                        }
                        title="Quitar exclusión global"
                        className="text-slate-400 hover:text-rose-600 dark:hover:text-rose-400"
                      >
                        <X className="h-3.5 w-3.5" />
                      </button>
                    </div>
                  ))}
                </div>
              )}
            </div>
          </section>
        </div>
      ) : null}

      {activeSubTab === "portability" ? (
        <div className="space-y-5">
          <section className="rounded-xl border border-slate-200/90 dark:border-zinc-800 bg-white dark:bg-zinc-900 p-5 shadow-xs space-y-4">
            <div>
              <h2 className="text-sm font-semibold text-slate-900 dark:text-zinc-100">
                Importar y exportar configuración completa (.json)
              </h2>
              <p className="mt-0.5 text-xs text-slate-500 dark:text-zinc-400">
                Incluye carpetas vigiladas, reglas personalizadas, exclusiones y preferencias de organización inteligente (esquema v{config.schema_version}, retrocompatible con v1).
              </p>
            </div>

            <div className="flex flex-wrap gap-3">
              <button
                type="button"
                disabled={busyImportExport}
                onClick={() => void handleImport()}
                className="inline-flex items-center gap-2 rounded-lg border border-slate-200 dark:border-zinc-700 bg-white dark:bg-zinc-800 px-4 py-2 text-sm font-medium text-slate-700 dark:text-zinc-200 hover:bg-slate-50 dark:hover:bg-zinc-700 disabled:opacity-50 transition-colors"
              >
                <Upload className="h-4 w-4 text-sky-600 dark:text-sky-400" />
                <span>Importar configuración (.json)</span>
              </button>

              <button
                type="button"
                disabled={busyImportExport}
                onClick={() => void handleExport()}
                className="inline-flex items-center gap-2 rounded-lg bg-sky-600 hover:bg-sky-700 dark:bg-sky-600 dark:hover:bg-sky-500 px-4 py-2 text-sm font-medium text-white shadow-xs disabled:opacity-50 transition-colors"
              >
                <Download className="h-4 w-4" />
                <span>Exportar configuración (.json)</span>
              </button>
            </div>
          </section>

          <section className="rounded-xl border border-slate-200/90 dark:border-zinc-800 bg-white dark:bg-zinc-900 p-5 shadow-xs">
            <h2 className="text-sm font-semibold text-slate-900 dark:text-zinc-100">
              Telemetría y esquema
            </h2>
            <dl className="mt-3 grid grid-cols-1 sm:grid-cols-3 gap-3 text-xs">
              <div className="rounded-lg bg-slate-50 dark:bg-zinc-950/60 border border-slate-200/80 dark:border-zinc-800 p-3">
                <dt className="text-slate-500 dark:text-zinc-400">
                  Versión de esquema
                </dt>
                <dd className="mt-1 font-mono font-semibold text-slate-800 dark:text-zinc-200">
                  v{config.schema_version}
                </dd>
              </div>
              <div className="rounded-lg bg-slate-50 dark:bg-zinc-950/60 border border-slate-200/80 dark:border-zinc-800 p-3">
                <dt className="text-slate-500 dark:text-zinc-400">
                  Ecos suprimidos
                </dt>
                <dd className="mt-1 font-mono font-semibold text-slate-800 dark:text-zinc-200">
                  {status?.suppressed_echo_entries ?? 0}
                </dd>
              </div>
              <div className="rounded-lg bg-slate-50 dark:bg-zinc-950/60 border border-slate-200/80 dark:border-zinc-800 p-3">
                <dt className="text-slate-500 dark:text-zinc-400">
                  Recuperaciones del watcher
                </dt>
                <dd className="mt-1 font-mono font-semibold text-slate-800 dark:text-zinc-200">
                  {status?.overflow_recoveries ?? 0}
                </dd>
              </div>
            </dl>
          </section>
        </div>
      ) : null}
    </div>
  );
}
