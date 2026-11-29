import { useEffect, useMemo, useState } from "react";
import {
  AlertCircle,
  ArrowDown,
  ArrowUp,
  Check,
  Copy,
  FolderOpen,
  Plus,
  ShieldAlert,
  Sparkles,
  Trash2,
} from "lucide-react";
import { keplerApi, normalizeIpcError } from "../api/kepler";
import { ActionBadge } from "../components/Badges";
import { ConfirmDialog } from "../components/ConfirmDialog";
import type {
  ComparisonOperator,
  Condition,
  MatchMode,
  Rule,
  RuleAction,
  RulesConfig,
  SizeUnit,
  TextOperator,
} from "../types/ipc";
import {
  renderDestinationPreview,
  renderTemplatePreview,
} from "../utils/format";

interface RulesViewProps {
  config: RulesConfig;
  onSaveConfig: (next: RulesConfig, successTitle: string) => Promise<void>;
}

const TEMPLATE_TOKENS = ["{year}", "{month}", "{day}", "{name}", "{ext}"];

function createDefaultCondition(kind: Condition["type"]): Condition {
  switch (kind) {
    case "extension":
      return { type: "extension", values: ["pdf"], negate: false };
    case "name_text":
      return {
        type: "name_text",
        operator: "contains",
        value: "",
        case_sensitive: false,
        negate: false,
      };
    case "glob":
      return {
        type: "glob",
        pattern: "*.pdf",
        case_sensitive: false,
        negate: false,
      };
    case "regex":
      return {
        type: "regex",
        pattern: "^Factura_.*\\.pdf$",
        case_sensitive: false,
        negate: false,
      };
    case "size":
      return {
        type: "size",
        operator: "greater_than",
        value: 1,
        unit: "megabytes",
      };
    case "age_days":
      return {
        type: "age_days",
        operator: "greater_or_equal",
        days: 30,
      };
  }
}

function createEmptyRule(priority: number): Rule {
  return {
    id: crypto.randomUUID(),
    name: "Nueva regla",
    enabled: true,
    folder_ids: [],
    priority,
    match_mode: "AND",
    conditions: [createDefaultCondition("extension")],
    action: {
      type: "move",
      destination_dir: "",
      rename_template: null,
    },
    stop_on_match: true,
  };
}

function sortRulesByPriority(rules: Rule[]): Rule[] {
  return [...rules].sort((a, b) => a.priority - b.priority);
}

export function RulesView({ config, onSaveConfig }: RulesViewProps) {
  const sortedRules = useMemo(
    () => sortRulesByPriority(config.rules),
    [config.rules]
  );

  const [selectedRuleId, setSelectedRuleId] = useState<string | null>(
    sortedRules[0]?.id ?? null
  );
  const [draft, setDraft] = useState<Rule | null>(
    sortedRules[0] ? structuredClone(sortedRules[0]) : null
  );
  const [isNewDraft, setIsNewDraft] = useState(false);
  const [validationError, setValidationError] = useState<string | null>(null);
  const [validationSuccess, setValidationSuccess] = useState(false);
  const [busy, setBusy] = useState(false);
  const [deleteTarget, setDeleteTarget] = useState<Rule | null>(null);

  useEffect(() => {
    if (isNewDraft) {
      return;
    }
    if (!selectedRuleId && sortedRules.length > 0) {
      setSelectedRuleId(sortedRules[0].id);
      setDraft(structuredClone(sortedRules[0]));
      return;
    }
    if (selectedRuleId) {
      const found = sortedRules.find((r) => r.id === selectedRuleId);
      if (found) {
        setDraft(structuredClone(found));
      } else if (sortedRules.length > 0) {
        setSelectedRuleId(sortedRules[0].id);
        setDraft(structuredClone(sortedRules[0]));
      } else {
        setSelectedRuleId(null);
        setDraft(null);
      }
    }
  }, [sortedRules, selectedRuleId, isNewDraft]);

  const handleSelectRule = (rule: Rule) => {
    setIsNewDraft(false);
    setSelectedRuleId(rule.id);
    setDraft(structuredClone(rule));
    setValidationError(null);
    setValidationSuccess(false);
  };

  const handleNewRule = () => {
    const nextPriority =
      sortedRules.length > 0
        ? Math.max(...sortedRules.map((r) => r.priority)) + 1
        : 1;
    const created = createEmptyRule(nextPriority);
    setIsNewDraft(true);
    setSelectedRuleId(created.id);
    setDraft(created);
    setValidationError(null);
    setValidationSuccess(false);
  };

  const handleDuplicateRule = async (rule: Rule) => {
    setValidationError(null);
    const nextPriority =
      sortedRules.length > 0
        ? Math.max(...sortedRules.map((r) => r.priority)) + 1
        : 1;
    const copyRule: Rule = {
      ...structuredClone(rule),
      id: crypto.randomUUID(),
      name: `${rule.name} (copia)`,
      enabled: false,
      priority: nextPriority,
    };
    setBusy(true);
    try {
      const next: RulesConfig = {
        ...config,
        rules: [...config.rules, copyRule],
      };
      await onSaveConfig(next, "Regla duplicada (desactivada por seguridad)");
      setIsNewDraft(false);
      setSelectedRuleId(copyRule.id);
      setDraft(copyRule);
    } catch (err) {
      const ipc = normalizeIpcError(err);
      setValidationError(`[${ipc.code}] ${ipc.message}`);
    } finally {
      setBusy(false);
    }
  };

  const handleToggleRuleEnabled = async (rule: Rule) => {
    setValidationError(null);
    setBusy(true);
    try {
      const candidate: Rule = { ...rule, enabled: !rule.enabled };
      await keplerApi.validateRule(candidate);
      const next: RulesConfig = {
        ...config,
        rules: config.rules.map((r) => (r.id === rule.id ? candidate : r)),
      };
      await onSaveConfig(
        next,
        candidate.enabled ? "Regla activada" : "Regla desactivada"
      );
    } catch (err) {
      const ipc = normalizeIpcError(err);
      setValidationError(`[${ipc.code}] ${ipc.message}`);
    } finally {
      setBusy(false);
    }
  };

  const handleMovePriority = async (index: number, direction: -1 | 1) => {
    const targetIndex = index + direction;
    if (targetIndex < 0 || targetIndex >= sortedRules.length) {
      return;
    }
    const reordered = [...sortedRules];
    const [item] = reordered.splice(index, 1);
    reordered.splice(targetIndex, 0, item);
    const reindexed = reordered.map((r, idx) => ({
      ...r,
      priority: idx + 1,
    }));
    setBusy(true);
    setValidationError(null);
    try {
      await onSaveConfig(
        { ...config, rules: reindexed },
        "Prioridad de reglas actualizada"
      );
    } catch (err) {
      const ipc = normalizeIpcError(err);
      setValidationError(`[${ipc.code}] ${ipc.message}`);
    } finally {
      setBusy(false);
    }
  };

  const handleConfirmDelete = async () => {
    if (!deleteTarget) {
      return;
    }
    setBusy(true);
    setValidationError(null);
    try {
      const remaining = config.rules
        .filter((r) => r.id !== deleteTarget.id)
        .map((r, idx) => ({ ...r, priority: idx + 1 }));
      await onSaveConfig(
        { ...config, rules: remaining },
        "Regla eliminada"
      );
      if (selectedRuleId === deleteTarget.id) {
        setIsNewDraft(false);
        setSelectedRuleId(remaining[0]?.id ?? null);
      }
      setDeleteTarget(null);
    } catch (err) {
      const ipc = normalizeIpcError(err);
      setValidationError(`[${ipc.code}] ${ipc.message}`);
    } finally {
      setBusy(false);
    }
  };

  const handleSaveDraft = async () => {
    if (!draft) {
      return;
    }
    setValidationError(null);
    setValidationSuccess(false);
    setBusy(true);
    try {
      const cleaned: Rule = {
        ...draft,
        name: draft.name.trim(),
        conditions: draft.conditions.map((cond) =>
          cond.type === "extension"
            ? {
                ...cond,
                values: cond.values
                  .map((v) => v.trim().replace(/^\.+/, ""))
                  .filter((v) => v.length > 0),
              }
            : cond
        ),
        action:
          draft.action.type === "move" || draft.action.type === "copy"
            ? {
                ...draft.action,
                destination_dir: draft.action.destination_dir.trim(),
                rename_template:
                  draft.action.rename_template &&
                  draft.action.rename_template.trim().length > 0
                    ? draft.action.rename_template.trim()
                    : null,
              }
            : draft.action.type === "rename"
              ? {
                  ...draft.action,
                  template: draft.action.template.trim(),
                }
              : draft.action,
      };

      await keplerApi.validateRule(cleaned);

      const exists = config.rules.some((r) => r.id === cleaned.id);
      const nextRules = exists
        ? config.rules.map((r) => (r.id === cleaned.id ? cleaned : r))
        : [...config.rules, cleaned];

      await onSaveConfig(
        { ...config, rules: nextRules },
        exists ? "Regla actualizada" : "Regla creada"
      );
      setIsNewDraft(false);
      setSelectedRuleId(cleaned.id);
      setDraft(cleaned);
      setValidationSuccess(true);
    } catch (err) {
      const ipc = normalizeIpcError(err);
      setValidationError(`[${ipc.code}] ${ipc.message}`);
    } finally {
      setBusy(false);
    }
  };

  const updateConditionAt = (idx: number, updated: Condition) => {
    if (!draft) {
      return;
    }
    const nextConditions = [...draft.conditions];
    nextConditions[idx] = updated;
    setDraft({ ...draft, conditions: nextConditions });
    setValidationSuccess(false);
  };

  const removeConditionAt = (idx: number) => {
    if (!draft) {
      return;
    }
    setDraft({
      ...draft,
      conditions: draft.conditions.filter((_, i) => i !== idx),
    });
    setValidationSuccess(false);
  };

  const handleActionTypeChange = (type: RuleAction["type"]) => {
    if (!draft) {
      return;
    }
    if (type === "move") {
      const prevDest =
        draft.action.type === "move" || draft.action.type === "copy"
          ? draft.action.destination_dir
          : "";
      setDraft({
        ...draft,
        action: { type: "move", destination_dir: prevDest, rename_template: null },
      });
    } else if (type === "copy") {
      const prevDest =
        draft.action.type === "move" || draft.action.type === "copy"
          ? draft.action.destination_dir
          : "";
      setDraft({
        ...draft,
        action: { type: "copy", destination_dir: prevDest, rename_template: null },
      });
    } else if (type === "rename") {
      setDraft({
        ...draft,
        action: { type: "rename", template: "{year}-{month}-{day}_{name}.{ext}" },
      });
    } else {
      setDraft({ ...draft, action: { type: "trash" } });
    }
    setValidationSuccess(false);
  };

  const pickDestinationFolder = async () => {
    if (!draft || (draft.action.type !== "move" && draft.action.type !== "copy")) {
      return;
    }
    const selected = await keplerApi.pickDirectory("Seleccionar carpeta destino");
    if (selected) {
      setDraft({
        ...draft,
        action: { ...draft.action, destination_dir: selected },
      });
      setValidationSuccess(false);
    }
  };

  const insertTokenIntoTemplate = (token: string) => {
    if (!draft) {
      return;
    }
    if (draft.action.type === "rename") {
      setDraft({
        ...draft,
        action: {
          ...draft.action,
          template: `${draft.action.template}${token}`,
        },
      });
    } else if (draft.action.type === "move" || draft.action.type === "copy") {
      const current = draft.action.rename_template ?? "";
      setDraft({
        ...draft,
        action: {
          ...draft.action,
          rename_template: `${current}${token}`,
        },
      });
    }
  };

  return (
    <div className="space-y-6">
      <div className="flex flex-col sm:flex-row sm:items-center sm:justify-between gap-4">
        <div>
          <h1 className="text-2xl font-semibold text-slate-900 dark:text-zinc-100">
            Editor de reglas
          </h1>
          <p className="mt-1 text-sm text-slate-600 dark:text-zinc-400">
            Define condiciones, acciones, plantillas de nombre y orden de evaluación sin escribir JSON.
          </p>
        </div>

        <button
          type="button"
          onClick={handleNewRule}
          className="inline-flex items-center gap-2 rounded-lg bg-sky-600 hover:bg-sky-700 dark:bg-sky-600 dark:hover:bg-sky-500 px-4 py-2 text-sm font-medium text-white shadow-xs transition-colors"
        >
          <Plus className="h-4 w-4" />
          <span>Nueva regla</span>
        </button>
      </div>

      <div className="grid grid-cols-1 xl:grid-cols-12 gap-5 items-start">
        <section className="xl:col-span-5 rounded-lg border border-slate-200/90 dark:border-zinc-800 bg-white dark:bg-zinc-900 shadow-xs overflow-hidden">
          <div className="px-4 py-3 border-b border-slate-200/80 dark:border-zinc-800 flex items-center justify-between">
            <h2 className="text-sm font-semibold text-slate-900 dark:text-zinc-100">
              Reglas por prioridad ({sortedRules.length})
            </h2>
            <span className="text-[11px] text-slate-500 dark:text-zinc-400">
              Menor número = se evalúa antes
            </span>
          </div>

          {sortedRules.length === 0 ? (
            <div className="p-6 text-center text-sm text-slate-500 dark:text-zinc-400">
              Todavía no tienes reglas. Crea la primera para empezar.
            </div>
          ) : (
            <div className="divide-y divide-slate-200/80 dark:divide-zinc-800">
              {sortedRules.map((rule, index) => {
                const selected = !isNewDraft && selectedRuleId === rule.id;
                return (
                  <div
                    key={rule.id}
                    className={`p-3.5 transition-colors ${
                      selected
                        ? "bg-sky-50/70 dark:bg-sky-950/30"
                        : "hover:bg-slate-50 dark:hover:bg-zinc-800/40"
                    }`}
                  >
                    <div className="flex items-start justify-between gap-2">
                      <button
                        type="button"
                        onClick={() => handleSelectRule(rule)}
                        className="text-left flex-1 min-w-0"
                      >
                        <div className="flex items-center gap-2">
                          <span className="inline-flex h-5 w-5 items-center justify-center rounded bg-slate-100 dark:bg-zinc-800 text-[11px] font-semibold text-slate-700 dark:text-zinc-300 tabular-nums shrink-0">
                            {index + 1}
                          </span>
                          <p className="text-sm font-semibold text-slate-900 dark:text-zinc-100 truncate">
                            {rule.name}
                          </p>
                        </div>
                        <div className="mt-1.5 flex flex-wrap items-center gap-1.5">
                          <ActionBadge kind={rule.action.type} />
                          <span className="text-[11px] text-slate-500 dark:text-zinc-400">
                            {rule.match_mode} · {rule.conditions.length} cond.
                          </span>
                          {rule.stop_on_match ? (
                            <span className="text-[11px] text-slate-500 dark:text-zinc-400">
                              · Detener al coincidir
                            </span>
                          ) : null}
                        </div>
                      </button>

                      <div className="flex items-center gap-1 shrink-0">
                        <input
                          type="checkbox"
                          checked={rule.enabled}
                          disabled={busy}
                          aria-label={`Activar regla ${rule.name}`}
                          onChange={() => void handleToggleRuleEnabled(rule)}
                          className="h-4 w-4 rounded border-slate-300 text-sky-600 focus:ring-sky-500 mr-1"
                        />
                        <button
                          type="button"
                          disabled={busy || index === 0}
                          onClick={() => void handleMovePriority(index, -1)}
                          title="Subir prioridad"
                          className="rounded p-1 text-slate-500 hover:bg-slate-200/70 dark:hover:bg-zinc-800 disabled:opacity-30"
                        >
                          <ArrowUp className="h-3.5 w-3.5" />
                        </button>
                        <button
                          type="button"
                          disabled={busy || index === sortedRules.length - 1}
                          onClick={() => void handleMovePriority(index, 1)}
                          title="Bajar prioridad"
                          className="rounded p-1 text-slate-500 hover:bg-slate-200/70 dark:hover:bg-zinc-800 disabled:opacity-30"
                        >
                          <ArrowDown className="h-3.5 w-3.5" />
                        </button>
                        <button
                          type="button"
                          disabled={busy}
                          onClick={() => void handleDuplicateRule(rule)}
                          title="Duplicar regla"
                          className="rounded p-1 text-slate-500 hover:bg-slate-200/70 dark:hover:bg-zinc-800 disabled:opacity-30"
                        >
                          <Copy className="h-3.5 w-3.5" />
                        </button>
                        <button
                          type="button"
                          disabled={busy}
                          onClick={() => setDeleteTarget(rule)}
                          title="Eliminar regla"
                          className="rounded p-1 text-rose-500 hover:bg-rose-50 dark:hover:bg-rose-950/60 disabled:opacity-30"
                        >
                          <Trash2 className="h-3.5 w-3.5" />
                        </button>
                      </div>
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </section>

        <section className="xl:col-span-7 rounded-lg border border-slate-200/90 dark:border-zinc-800 bg-white dark:bg-zinc-900 p-5 shadow-xs space-y-5">
          {!draft ? (
            <div className="py-12 text-center text-sm text-slate-500 dark:text-zinc-400">
              Selecciona una regla de la lista o haz clic en &quot;Nueva regla&quot;.
            </div>
          ) : (
            <>
              <div className="flex flex-wrap items-center justify-between gap-3 border-b border-slate-200/80 dark:border-zinc-800 pb-4">
                <div>
                  <h2 className="text-base font-semibold text-slate-900 dark:text-zinc-100">
                    {isNewDraft ? "Crear nueva regla" : "Editar regla"}
                  </h2>
                  <p className="text-xs text-slate-500 dark:text-zinc-400">
                    Se validarán rutas protegidas, expresiones y posibles ciclos antes de guardar.
                  </p>
                </div>

                <label className="inline-flex items-center gap-2 text-xs font-medium text-slate-700 dark:text-zinc-300 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={draft.enabled}
                    onChange={(event) =>
                      setDraft({ ...draft, enabled: event.target.checked })
                    }
                    className="h-4 w-4 rounded border-slate-300 text-sky-600 focus:ring-sky-500"
                  />
                  <span>Regla activa</span>
                </label>
              </div>

              {validationError ? (
                <div className="flex items-start gap-2.5 rounded-lg border border-rose-200 dark:border-rose-900/70 bg-rose-50 dark:bg-rose-950/50 p-3.5 text-xs text-rose-800 dark:text-rose-200">
                  <AlertCircle className="h-4 w-4 shrink-0 mt-0.5 text-rose-600 dark:text-rose-400" />
                  <p className="leading-relaxed">{validationError}</p>
                </div>
              ) : null}

              {validationSuccess ? (
                <div className="flex items-center gap-2 rounded-lg border border-emerald-200 dark:border-emerald-900/70 bg-emerald-50 dark:bg-emerald-950/50 p-3 text-xs text-emerald-800 dark:text-emerald-200">
                  <Check className="h-4 w-4 shrink-0 text-emerald-600 dark:text-emerald-400" />
                  <span>Regla validada sin ciclos y guardada en rules.json.</span>
                </div>
              ) : null}

              <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
                <div>
                  <label className="block text-xs font-medium text-slate-700 dark:text-zinc-300 mb-1.5">
                    Nombre de la regla
                  </label>
                  <input
                    type="text"
                    value={draft.name}
                    onChange={(event) =>
                      setDraft({ ...draft, name: event.target.value })
                    }
                    placeholder="Ej. Archivar facturas PDF"
                    className="w-full rounded-lg border border-slate-200 dark:border-zinc-700 bg-slate-50 dark:bg-zinc-950 px-3 py-2 text-sm text-slate-900 dark:text-zinc-100 focus:outline-none focus:ring-2 focus:ring-sky-500"
                  />
                </div>

                <div className="flex flex-col justify-end gap-2">
                  <label className="inline-flex items-center gap-2 text-xs font-medium text-slate-700 dark:text-zinc-300 cursor-pointer">
                    <input
                      type="checkbox"
                      checked={draft.stop_on_match}
                      onChange={(event) =>
                        setDraft({
                          ...draft,
                          stop_on_match: event.target.checked,
                        })
                      }
                      className="h-4 w-4 rounded border-slate-300 text-sky-600 focus:ring-sky-500"
                    />
                    <span>Detener evaluación si coincide</span>
                  </label>
                </div>
              </div>

              <div>
                <div className="flex items-center justify-between mb-1.5">
                  <label className="text-xs font-medium text-slate-700 dark:text-zinc-300">
                    Carpetas de origen
                  </label>
                  <button
                    type="button"
                    onClick={() => setDraft({ ...draft, folder_ids: [] })}
                    className="text-[11px] text-sky-600 dark:text-sky-400 hover:underline"
                  >
                    Aplicar a todas
                  </button>
                </div>

                {config.watched_folders.length === 0 ? (
                  <p className="text-xs text-amber-600 dark:text-amber-400">
                    Agrega primero una carpeta en &quot;Carpetas vigiladas&quot; o déjalo vacío para aplicar a todas.
                  </p>
                ) : (
                  <div className="flex flex-wrap gap-2">
                    <button
                      type="button"
                      onClick={() => setDraft({ ...draft, folder_ids: [] })}
                      className={`rounded-lg border px-2.5 py-1 text-xs font-medium transition-colors ${
                        draft.folder_ids.length === 0
                          ? "border-sky-300 bg-sky-50 text-sky-700 dark:border-sky-800 dark:bg-sky-950/60 dark:text-sky-300"
                          : "border-slate-200 dark:border-zinc-700 text-slate-600 dark:text-zinc-400"
                      }`}
                    >
                      Todas las carpetas activas
                    </button>
                    {config.watched_folders.map((folder) => {
                      const active = draft.folder_ids.includes(folder.id);
                      return (
                        <button
                          key={folder.id}
                          type="button"
                          onClick={() => {
                            const exists = draft.folder_ids.includes(folder.id);
                            const nextIds = exists
                              ? draft.folder_ids.filter((id) => id !== folder.id)
                              : [...draft.folder_ids, folder.id];
                            setDraft({ ...draft, folder_ids: nextIds });
                          }}
                          className={`rounded-lg border px-2.5 py-1 text-xs font-medium transition-colors ${
                            active
                              ? "border-sky-300 bg-sky-50 text-sky-700 dark:border-sky-800 dark:bg-sky-950/60 dark:text-sky-300"
                              : "border-slate-200 dark:border-zinc-700 text-slate-600 dark:text-zinc-400"
                          }`}
                        >
                          {folder.name}
                        </button>
                      );
                    })}
                  </div>
                )}
              </div>

              <div className="space-y-3 rounded-lg border border-slate-200/80 dark:border-zinc-800 bg-slate-50/70 dark:bg-zinc-950/50 p-4">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="flex items-center gap-2">
                    <span className="text-xs font-semibold text-slate-800 dark:text-zinc-200">
                      Coincidir cuando se cumplan:
                    </span>
                    <select
                      value={draft.match_mode}
                      onChange={(event) =>
                        setDraft({
                          ...draft,
                          match_mode: event.target.value as MatchMode,
                        })
                      }
                      className="rounded-lg border border-slate-200 dark:border-zinc-700 bg-white dark:bg-zinc-900 px-2.5 py-1 text-xs font-medium text-slate-800 dark:text-zinc-200"
                    >
                      <option value="AND">Todas las condiciones (AND)</option>
                      <option value="OR">Cualquiera de las condiciones (OR)</option>
                    </select>
                  </div>

                  <button
                    type="button"
                    onClick={() =>
                      setDraft({
                        ...draft,
                        conditions: [
                          ...draft.conditions,
                          createDefaultCondition("extension"),
                        ],
                      })
                    }
                    className="inline-flex items-center gap-1 rounded-lg border border-slate-200 dark:border-zinc-700 bg-white dark:bg-zinc-900 px-2.5 py-1 text-xs font-medium text-slate-700 dark:text-zinc-200 hover:bg-slate-100 dark:hover:bg-zinc-800"
                  >
                    <Plus className="h-3.5 w-3.5" />
                    <span>Agregar condición</span>
                  </button>
                </div>

                {draft.conditions.length === 0 ? (
                  <p className="text-xs text-amber-700 dark:text-amber-300">
                    Sin condiciones la regla nunca coincidirá (seguro anti-movimientos masivos). Agrega al menos una condición.
                  </p>
                ) : (
                  <div className="space-y-2.5">
                    {draft.conditions.map((cond, idx) => (
                      <ConditionRowEditor
                        key={idx}
                        condition={cond}
                        onChange={(updated) => updateConditionAt(idx, updated)}
                        onRemove={() => removeConditionAt(idx)}
                      />
                    ))}
                  </div>
                )}
              </div>

              <div className="space-y-3 rounded-lg border border-slate-200/80 dark:border-zinc-800 bg-slate-50/70 dark:bg-zinc-950/50 p-4">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <span className="text-xs font-semibold text-slate-800 dark:text-zinc-200">
                    Acción a ejecutar
                  </span>
                  <div className="flex flex-wrap gap-1.5">
                    {(
                      [
                        { id: "move", label: "Mover" },
                        { id: "copy", label: "Copiar" },
                        { id: "rename", label: "Renombrar" },
                        { id: "trash", label: "Papelera" },
                      ] as const
                    ).map((opt) => (
                      <button
                        key={opt.id}
                        type="button"
                        onClick={() => handleActionTypeChange(opt.id)}
                        className={`rounded-lg border px-3 py-1 text-xs font-medium transition-colors ${
                          draft.action.type === opt.id
                            ? "border-sky-300 bg-sky-50 text-sky-700 dark:border-sky-800 dark:bg-sky-950/60 dark:text-sky-300"
                            : "border-slate-200 dark:border-zinc-700 bg-white dark:bg-zinc-900 text-slate-600 dark:text-zinc-300"
                        }`}
                      >
                        {opt.label}
                      </button>
                    ))}
                  </div>
                </div>

                {draft.action.type === "move" || draft.action.type === "copy" ? (
                  <div className="space-y-3">
                    <div>
                      <label className="block text-xs font-medium text-slate-700 dark:text-zinc-300 mb-1">
                        Carpeta destino (admite {"{year}"}, {"{month}"}, {"{day}"})
                      </label>
                      <div className="flex gap-2">
                        <input
                          type="text"
                          value={draft.action.destination_dir}
                          onChange={(event) => {
                            if (
                              draft.action.type === "move" ||
                              draft.action.type === "copy"
                            ) {
                              setDraft({
                                ...draft,
                                action: {
                                  ...draft.action,
                                  destination_dir: event.target.value,
                                },
                              });
                            }
                          }}
                          placeholder="Ej. D:\Archivo\{year}\{month}"
                          className="flex-1 rounded-lg border border-slate-200 dark:border-zinc-700 bg-white dark:bg-zinc-900 px-3 py-1.5 text-xs font-mono text-slate-900 dark:text-zinc-100"
                        />
                        <button
                          type="button"
                          onClick={() => void pickDestinationFolder()}
                          className="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 dark:border-zinc-700 bg-white dark:bg-zinc-900 px-3 py-1.5 text-xs font-medium text-slate-700 dark:text-zinc-200 hover:bg-slate-100 dark:hover:bg-zinc-800"
                        >
                          <FolderOpen className="h-3.5 w-3.5" />
                          <span>Elegir</span>
                        </button>
                      </div>
                    </div>

                    <div>
                      <label className="block text-xs font-medium text-slate-700 dark:text-zinc-300 mb-1">
                        Plantilla de renombrado opcional (vacío = conservar nombre original)
                      </label>
                      <input
                        type="text"
                        value={draft.action.rename_template ?? ""}
                        onChange={(event) => {
                          if (
                            draft.action.type === "move" ||
                            draft.action.type === "copy"
                          ) {
                            setDraft({
                              ...draft,
                              action: {
                                ...draft.action,
                                rename_template: event.target.value,
                              },
                            });
                          }
                        }}
                        placeholder="{year}-{month}-{day}_{name}.{ext}"
                        className="w-full rounded-lg border border-slate-200 dark:border-zinc-700 bg-white dark:bg-zinc-900 px-3 py-1.5 text-xs font-mono text-slate-900 dark:text-zinc-100"
                      />
                    </div>
                  </div>
                ) : null}

                {draft.action.type === "rename" ? (
                  <div>
                    <label className="block text-xs font-medium text-slate-700 dark:text-zinc-300 mb-1">
                      Plantilla de nuevo nombre
                    </label>
                    <input
                      type="text"
                      value={draft.action.template}
                      onChange={(event) =>
                        setDraft({
                          ...draft,
                          action: {
                            type: "rename",
                            template: event.target.value,
                          },
                        })
                      }
                      placeholder="{year}-{month}-{day}_{name}.{ext}"
                      className="w-full rounded-lg border border-slate-200 dark:border-zinc-700 bg-white dark:bg-zinc-900 px-3 py-1.5 text-xs font-mono text-slate-900 dark:text-zinc-100"
                    />
                  </div>
                ) : null}

                {draft.action.type === "trash" ? (
                  <div className="flex items-start gap-2.5 rounded-lg border border-amber-200 dark:border-amber-900/70 bg-amber-50 dark:bg-amber-950/40 p-3 text-xs text-amber-800 dark:text-amber-200">
                    <ShieldAlert className="h-4 w-4 shrink-0 mt-0.5 text-amber-600 dark:text-amber-400" />
                    <p className="leading-relaxed">
                      Esta acción envía los archivos a la <strong>Papelera de Reciclaje de Windows</strong> (nunca realiza borrado permanente). Si necesitas recuperarlos después, podrás restaurarlos directamente desde la Papelera.
                    </p>
                  </div>
                ) : (
                  <TemplateLivePreview
                    action={draft.action}
                    onInsertToken={insertTokenIntoTemplate}
                  />
                )}
              </div>

              <div className="flex justify-end gap-2.5 pt-2">
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => void handleSaveDraft()}
                  className="inline-flex items-center gap-2 rounded-lg bg-sky-600 hover:bg-sky-700 dark:bg-sky-600 dark:hover:bg-sky-500 px-4 py-2 text-sm font-medium text-white shadow-xs disabled:opacity-50 transition-colors"
                >
                  <Check className="h-4 w-4" />
                  <span>{busy ? "Validando..." : "Validar y guardar regla"}</span>
                </button>
              </div>
            </>
          )}
        </section>
      </div>

      <ConfirmDialog
        open={deleteTarget !== null}
        title="Eliminar regla"
        description={
          deleteTarget
            ? `Se eliminará la regla "${deleteTarget.name}" de rules.json. Esta acción no modifica archivos ya procesados.`
            : ""
        }
        confirmLabel="Eliminar regla"
        destructive
        busy={busy}
        onConfirm={() => void handleConfirmDelete()}
        onCancel={() => setDeleteTarget(null)}
      />
    </div>
  );
}

function TemplateLivePreview({
  action,
  onInsertToken,
}: {
  action: RuleAction;
  onInsertToken: (token: string) => void;
}) {
  if (action.type === "trash") {
    return null;
  }

  const templateValue =
    action.type === "rename"
      ? action.template
      : action.rename_template ?? "{name}.{ext}";

  const filePreview = renderTemplatePreview(templateValue, "Factura_Marzo.pdf");
  const dirPreview =
    action.type === "move" || action.type === "copy"
      ? renderDestinationPreview(action.destination_dir || "C:\\Destino", "Factura_Marzo.pdf")
      : null;

  return (
    <div className="rounded-lg border border-sky-200/80 dark:border-sky-900/60 bg-white dark:bg-zinc-900 p-3 space-y-2">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <span className="inline-flex items-center gap-1.5 text-[11px] font-semibold text-sky-700 dark:text-sky-300">
          <Sparkles className="h-3.5 w-3.5" />
          Vista previa con &quot;Factura_Marzo.pdf&quot;
        </span>
        <div className="flex flex-wrap gap-1">
          {TEMPLATE_TOKENS.map((token) => (
            <button
              key={token}
              type="button"
              onClick={() => onInsertToken(token)}
              className="rounded border border-slate-200 dark:border-zinc-700 bg-slate-50 dark:bg-zinc-800 px-1.5 py-0.5 text-[11px] font-mono text-slate-700 dark:text-zinc-300 hover:bg-sky-50 dark:hover:bg-sky-950/60"
            >
              {token}
            </button>
          ))}
        </div>
      </div>

      {filePreview.error ? (
        <p className="text-xs text-rose-600 dark:text-rose-400">
          {filePreview.error}
        </p>
      ) : (
        <p className="text-xs font-mono text-slate-800 dark:text-zinc-200 break-all">
          {dirPreview ? `${dirPreview.replace(/[\\/]+$/, "")}\\` : ""}
          <span className="font-semibold text-sky-700 dark:text-sky-300">
            {filePreview.preview || "Factura_Marzo.pdf"}
          </span>
        </p>
      )}
    </div>
  );
}

function ConditionRowEditor({
  condition,
  onChange,
  onRemove,
}: {
  condition: Condition;
  onChange: (next: Condition) => void;
  onRemove: () => void;
}) {
  return (
    <div className="rounded-lg border border-slate-200 dark:border-zinc-800 bg-white dark:bg-zinc-900 p-3 flex flex-col gap-2.5">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <select
          value={condition.type}
          onChange={(event) =>
            onChange(
              createDefaultCondition(event.target.value as Condition["type"])
            )
          }
          className="rounded-lg border border-slate-200 dark:border-zinc-700 bg-slate-50 dark:bg-zinc-950 px-2.5 py-1 text-xs font-medium text-slate-800 dark:text-zinc-200"
        >
          <option value="extension">Extensión</option>
          <option value="name_text">Texto en nombre</option>
          <option value="glob">Patrón Glob</option>
          <option value="regex">Expresión regular (Regex)</option>
          <option value="size">Tamaño</option>
          <option value="age_days">Antigüedad (días)</option>
        </select>

        <button
          type="button"
          onClick={onRemove}
          className="rounded p-1 text-slate-400 hover:text-rose-600 hover:bg-rose-50 dark:hover:bg-rose-950/60"
          title="Quitar condición"
        >
          <Trash2 className="h-3.5 w-3.5" />
        </button>
      </div>

      {condition.type === "extension" ? (
        <div className="flex flex-wrap items-center gap-2">
          <input
            type="text"
            value={condition.values.join(", ")}
            onChange={(event) =>
              onChange({
                ...condition,
                values: event.target.value.split(","),
              })
            }
            placeholder="pdf, docx, xlsx"
            className="flex-1 min-w-[180px] rounded-lg border border-slate-200 dark:border-zinc-700 bg-slate-50 dark:bg-zinc-950 px-2.5 py-1.5 text-xs font-mono text-slate-900 dark:text-zinc-100"
          />
          <label className="inline-flex items-center gap-1.5 text-xs text-slate-600 dark:text-zinc-400">
            <input
              type="checkbox"
              checked={condition.negate}
              onChange={(event) =>
                onChange({ ...condition, negate: event.target.checked })
              }
              className="h-3.5 w-3.5 rounded border-slate-300 text-sky-600"
            />
            <span>Negar</span>
          </label>
        </div>
      ) : null}

      {condition.type === "name_text" ? (
        <div className="flex flex-wrap items-center gap-2">
          <select
            value={condition.operator}
            onChange={(event) =>
              onChange({
                ...condition,
                operator: event.target.value as TextOperator,
              })
            }
            className="rounded-lg border border-slate-200 dark:border-zinc-700 bg-slate-50 dark:bg-zinc-950 px-2 py-1.5 text-xs text-slate-800 dark:text-zinc-200"
          >
            <option value="contains">Contiene</option>
            <option value="starts_with">Empieza con</option>
            <option value="ends_with">Termina con</option>
            <option value="equals">Es igual a</option>
          </select>
          <input
            type="text"
            value={condition.value}
            onChange={(event) =>
              onChange({ ...condition, value: event.target.value })
            }
            placeholder="Texto a buscar"
            className="flex-1 min-w-[150px] rounded-lg border border-slate-200 dark:border-zinc-700 bg-slate-50 dark:bg-zinc-950 px-2.5 py-1.5 text-xs text-slate-900 dark:text-zinc-100"
          />
          <label className="inline-flex items-center gap-1 text-xs text-slate-600 dark:text-zinc-400">
            <input
              type="checkbox"
              checked={condition.case_sensitive}
              onChange={(event) =>
                onChange({
                  ...condition,
                  case_sensitive: event.target.checked,
                })
              }
              className="h-3.5 w-3.5 rounded border-slate-300 text-sky-600"
            />
            <span>Mayúsc./Minúsc.</span>
          </label>
          <label className="inline-flex items-center gap-1 text-xs text-slate-600 dark:text-zinc-400">
            <input
              type="checkbox"
              checked={condition.negate}
              onChange={(event) =>
                onChange({ ...condition, negate: event.target.checked })
              }
              className="h-3.5 w-3.5 rounded border-slate-300 text-sky-600"
            />
            <span>Negar</span>
          </label>
        </div>
      ) : null}

      {condition.type === "glob" || condition.type === "regex" ? (
        <div className="flex flex-wrap items-center gap-2">
          <input
            type="text"
            value={condition.pattern}
            onChange={(event) =>
              onChange({ ...condition, pattern: event.target.value })
            }
            placeholder={
              condition.type === "glob" ? "Factura_*.pdf" : "^INV-\\d{4}\\.pdf$"
            }
            className="flex-1 min-w-[180px] rounded-lg border border-slate-200 dark:border-zinc-700 bg-slate-50 dark:bg-zinc-950 px-2.5 py-1.5 text-xs font-mono text-slate-900 dark:text-zinc-100"
          />
          <label className="inline-flex items-center gap-1 text-xs text-slate-600 dark:text-zinc-400">
            <input
              type="checkbox"
              checked={condition.case_sensitive}
              onChange={(event) =>
                onChange({
                  ...condition,
                  case_sensitive: event.target.checked,
                })
              }
              className="h-3.5 w-3.5 rounded border-slate-300 text-sky-600"
            />
            <span>Mayúsc./Minúsc.</span>
          </label>
          <label className="inline-flex items-center gap-1 text-xs text-slate-600 dark:text-zinc-400">
            <input
              type="checkbox"
              checked={condition.negate}
              onChange={(event) =>
                onChange({ ...condition, negate: event.target.checked })
              }
              className="h-3.5 w-3.5 rounded border-slate-300 text-sky-600"
            />
            <span>Negar</span>
          </label>
        </div>
      ) : null}

      {condition.type === "size" ? (
        <div className="flex flex-wrap items-center gap-2">
          <select
            value={condition.operator}
            onChange={(event) =>
              onChange({
                ...condition,
                operator: event.target.value as ComparisonOperator,
              })
            }
            className="rounded-lg border border-slate-200 dark:border-zinc-700 bg-slate-50 dark:bg-zinc-950 px-2 py-1.5 text-xs text-slate-800 dark:text-zinc-200"
          >
            <option value="greater_than">Mayor que (&gt;)</option>
            <option value="greater_or_equal">Mayor o igual (&gt;=)</option>
            <option value="less_than">Menor que (&lt;)</option>
            <option value="less_or_equal">Menor o igual (&lt;=)</option>
            <option value="equal">Igual a (=)</option>
          </select>
          <input
            type="number"
            min={0}
            value={condition.value}
            onChange={(event) =>
              onChange({
                ...condition,
                value: Math.max(0, Number(event.target.value) || 0),
              })
            }
            className="w-28 rounded-lg border border-slate-200 dark:border-zinc-700 bg-slate-50 dark:bg-zinc-950 px-2.5 py-1.5 text-xs tabular-nums text-slate-900 dark:text-zinc-100"
          />
          <select
            value={condition.unit}
            onChange={(event) =>
              onChange({
                ...condition,
                unit: event.target.value as SizeUnit,
              })
            }
            className="rounded-lg border border-slate-200 dark:border-zinc-700 bg-slate-50 dark:bg-zinc-950 px-2 py-1.5 text-xs text-slate-800 dark:text-zinc-200"
          >
            <option value="bytes">Bytes</option>
            <option value="kilobytes">KB</option>
            <option value="megabytes">MB</option>
            <option value="gigabytes">GB</option>
          </select>
        </div>
      ) : null}

      {condition.type === "age_days" ? (
        <div className="flex flex-wrap items-center gap-2">
          <select
            value={condition.operator}
            onChange={(event) =>
              onChange({
                ...condition,
                operator: event.target.value as ComparisonOperator,
              })
            }
            className="rounded-lg border border-slate-200 dark:border-zinc-700 bg-slate-50 dark:bg-zinc-950 px-2 py-1.5 text-xs text-slate-800 dark:text-zinc-200"
          >
            <option value="greater_than">Más de (&gt;)</option>
            <option value="greater_or_equal">Al menos (&gt;=)</option>
            <option value="less_than">Menos de (&lt;)</option>
            <option value="less_or_equal">Como máximo (&lt;=)</option>
            <option value="equal">Exactamente (=)</option>
          </select>
          <input
            type="number"
            min={0}
            value={condition.days}
            onChange={(event) =>
              onChange({
                ...condition,
                days: Math.max(0, Number(event.target.value) || 0),
              })
            }
            className="w-24 rounded-lg border border-slate-200 dark:border-zinc-700 bg-slate-50 dark:bg-zinc-950 px-2.5 py-1.5 text-xs tabular-nums text-slate-900 dark:text-zinc-100"
          />
          <span className="text-xs text-slate-600 dark:text-zinc-400">
            días sin modificar
          </span>
        </div>
      ) : null}
    </div>
  );
}
