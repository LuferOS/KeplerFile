import { useEffect, useState } from "react";
import {
  BrainCircuit,
  Check,
  Database,
  Download,
  FolderOpen,
  Monitor,
  Moon,
  Plus,
  Power,
  Save,
  Settings2,
  ShieldCheck,
  Sun,
  Upload,
  X,
} from "lucide-react";
import { keplerApi, normalizeIpcError } from "../api/kepler";
import { ExclusionKindBadge } from "../components/Badges";
import type {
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
} from "../types/ipc";
import {
  translateCombinedPipeline,
  translateDateCriterion,
  translateDateFormat,
  translateOrganizationMode,
  translateTopicFallback,
} from "../utils/format";

type SettingsTab = "general" | "smart" | "security" | "portability";

interface SettingsViewProps {
  status: AppStatusDto | null;
  config: RulesConfig;
  theme: ThemeMode;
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
    id: "combined",
    title: "Modo combinado",
    desc: "Encadena reglas manuales con categorías, fechas o temas.",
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
    setGlobalExclusionsDraft(config.global_exclusions);
    setDebounceMsDraft(config.debounce_ms);
    setConfirmBeforeApplyDraft(config.confirm_before_apply);
  }, [config]);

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

            <div className="grid grid-cols-1 md:grid-cols-3 lg:grid-cols-5 gap-2.5">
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
