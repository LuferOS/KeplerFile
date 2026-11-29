import { useState } from "react";
import { CheckCircle2, KeyRound, PlugZap, ShieldCheck, Trash2 } from "lucide-react";
import { keplerApi, normalizeIpcError } from "../api/kepler";
import type {
  AiKeyStatusDto,
  AiProviderConfig,
  AiProviderKind,
  AiSettings,
  AiSlot,
} from "../types/ipc";
import { defaultAiProviderForKind, translateAiProviderKind } from "../utils/format";

interface AiProviderCardProps {
  title: string;
  subtitle: string;
  slot: AiSlot;
  provider: AiProviderConfig;
  aiDraft: AiSettings;
  keyStatus: AiKeyStatusDto | null;
  onChangeProvider: (next: AiProviderConfig) => void;
  onKeyStatusUpdated: (status: AiKeyStatusDto) => void;
  onNotifySuccess: (title: string, description?: string) => void;
  onNotifyError: (code: string, message: string) => void;
}

const PROVIDER_KINDS: AiProviderKind[] = [
  "gemini",
  "open_ai",
  "open_ai_compatible",
];

export function AiProviderCard({
  title,
  subtitle,
  slot,
  provider,
  aiDraft,
  keyStatus,
  onChangeProvider,
  onKeyStatusUpdated,
  onNotifySuccess,
  onNotifyError,
}: AiProviderCardProps) {
  const [apiKeyInput, setApiKeyInput] = useState("");
  const [busyKey, setBusyKey] = useState(false);
  const [testing, setTesting] = useState(false);
  const [testResult, setTestResult] = useState<string | null>(null);

  const handleChangeKind = (nextKind: AiProviderKind) => {
    const template = defaultAiProviderForKind(nextKind);
    setTestResult(null);
    onChangeProvider({
      ...template,
      custom_instructions: provider.custom_instructions,
    });
  };

  const handleSaveApiKey = async () => {
    const trimmed = apiKeyInput.trim();
    if (!trimmed) {
      onNotifyError("EMPTY_API_KEY", "Ingresa una clave API válida antes de guardar.");
      return;
    }
    setBusyKey(true);
    try {
      const updated = await keplerApi.setAiApiKey(slot, trimmed);
      onKeyStatusUpdated(updated);
      setApiKeyInput("");
      setTestResult(null);
      onNotifySuccess(
        "Clave API guardada de forma segura",
        "Almacenada en el Administrador de Credenciales de Windows."
      );
    } catch (err) {
      const ipc = normalizeIpcError(err);
      onNotifyError(ipc.code, ipc.message);
    } finally {
      setBusyKey(false);
    }
  };

  const handleClearApiKey = async () => {
    setBusyKey(true);
    try {
      const updated = await keplerApi.clearAiApiKey(slot);
      onKeyStatusUpdated(updated);
      setTestResult(null);
      onNotifySuccess("Clave API eliminada", "Se borró del Administrador de Credenciales.");
    } catch (err) {
      const ipc = normalizeIpcError(err);
      onNotifyError(ipc.code, ipc.message);
    } finally {
      setBusyKey(false);
    }
  };

  const handleTestConnection = async () => {
    setTesting(true);
    setTestResult(null);
    try {
      const message = await keplerApi.testAiConnection(slot, aiDraft);
      setTestResult(message);
      onNotifySuccess("Conexión IA verificada", message);
    } catch (err) {
      const ipc = normalizeIpcError(err);
      onNotifyError(ipc.code, ipc.message);
    } finally {
      setTesting(false);
    }
  };

  return (
    <section className="rounded-xl border border-slate-200/90 dark:border-zinc-800 bg-white dark:bg-zinc-900 p-5 shadow-xs space-y-4">
      <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-3">
        <div>
          <h3 className="text-sm font-semibold text-slate-900 dark:text-zinc-100">
            {title}
          </h3>
          <p className="text-xs text-slate-500 dark:text-zinc-400">{subtitle}</p>
        </div>

        <button
          type="button"
          disabled={testing || busyKey}
          onClick={() => void handleTestConnection()}
          className="inline-flex items-center gap-1.5 rounded-lg border border-sky-200 dark:border-sky-900 bg-sky-50 dark:bg-sky-950/60 px-3 py-1.5 text-xs font-medium text-sky-700 dark:text-sky-300 hover:bg-sky-100 dark:hover:bg-sky-900/60 disabled:opacity-50 transition-colors shrink-0"
        >
          <PlugZap className="h-3.5 w-3.5" />
          <span>{testing ? "Probando..." : "Probar conexión"}</span>
        </button>
      </div>

      {testResult ? (
        <div className="flex items-center gap-2 rounded-lg border border-emerald-200 dark:border-emerald-900 bg-emerald-50/80 dark:bg-emerald-950/50 px-3 py-2 text-xs text-emerald-800 dark:text-emerald-200">
          <CheckCircle2 className="h-4 w-4 text-emerald-600 dark:text-emerald-400 shrink-0" />
          <span>{testResult}</span>
        </div>
      ) : null}

      <div className="grid grid-cols-1 md:grid-cols-2 gap-3.5">
        <label className="block space-y-1 text-xs">
          <span className="font-medium text-slate-700 dark:text-zinc-300">
            Proveedor
          </span>
          <select
            value={provider.provider_kind}
            onChange={(event) =>
              handleChangeKind(event.target.value as AiProviderKind)
            }
            className="w-full rounded-lg border border-slate-200 dark:border-zinc-700 bg-slate-50 dark:bg-zinc-950 px-3 py-2 text-xs text-slate-900 dark:text-zinc-100"
          >
            {PROVIDER_KINDS.map((kind) => (
              <option key={kind} value={kind}>
                {translateAiProviderKind(kind)}
              </option>
            ))}
          </select>
        </label>

        <label className="block space-y-1 text-xs">
          <span className="font-medium text-slate-700 dark:text-zinc-300">
            Modelo
          </span>
          <input
            type="text"
            value={provider.model}
            onChange={(event) =>
              onChangeProvider({
                ...provider,
                model: event.target.value,
              })
            }
            placeholder="gemini-2.5-flash / gpt-4o-mini / qwen2.5:7b"
            className="w-full rounded-lg border border-slate-200 dark:border-zinc-700 bg-slate-50 dark:bg-zinc-950 px-3 py-2 text-xs font-mono text-slate-900 dark:text-zinc-100"
          />
        </label>
      </div>

      {provider.provider_kind === "open_ai_compatible" ? (
        <label className="block space-y-1 text-xs">
          <span className="font-medium text-slate-700 dark:text-zinc-300">
            URL base del endpoint (OpenAI-compatible / Ollama / OpenRouter)
          </span>
          <input
            type="url"
            value={provider.base_url}
            onChange={(event) =>
              onChangeProvider({
                ...provider,
                base_url: event.target.value,
              })
            }
            placeholder="http://127.0.0.1:11434/v1"
            className="w-full rounded-lg border border-slate-200 dark:border-zinc-700 bg-slate-50 dark:bg-zinc-950 px-3 py-2 text-xs font-mono text-slate-900 dark:text-zinc-100"
          />
        </label>
      ) : null}

      <div className="rounded-lg border border-slate-200/80 dark:border-zinc-800 bg-slate-50/70 dark:bg-zinc-950/50 p-3.5 space-y-2.5">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-2 text-xs font-medium text-slate-800 dark:text-zinc-200">
            <KeyRound className="h-3.5 w-3.5 text-sky-600 dark:text-sky-400" />
            <span>Clave API (Windows Credential Manager)</span>
          </div>

          {keyStatus?.has_api_key ? (
            <span className="inline-flex items-center gap-1.5 rounded-md border border-emerald-200 dark:border-emerald-900 bg-emerald-50 dark:bg-emerald-950/60 px-2 py-0.5 text-[11px] font-medium text-emerald-700 dark:text-emerald-300">
              <ShieldCheck className="h-3 w-3" />
              <span>
                Guardada de forma segura
                {keyStatus.masked_hint ? ` (${keyStatus.masked_hint})` : ""}
              </span>
            </span>
          ) : (
            <span className="text-[11px] text-slate-500 dark:text-zinc-400">
              {provider.provider_kind === "open_ai_compatible"
                ? "Sin clave (opcional para Ollama local)"
                : "Sin clave guardada"}
            </span>
          )}
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <input
            type="password"
            value={apiKeyInput}
            onChange={(event) => setApiKeyInput(event.target.value)}
            placeholder={
              keyStatus?.has_api_key
                ? "Escribe una nueva clave API para reemplazar..."
                : "Pega aquí tu clave API (nunca se guarda en rules.json)..."
            }
            autoComplete="off"
            className="flex-1 min-w-52 rounded-lg border border-slate-200 dark:border-zinc-700 bg-white dark:bg-zinc-900 px-3 py-1.5 text-xs text-slate-900 dark:text-zinc-100"
          />

          <button
            type="button"
            disabled={busyKey || apiKeyInput.trim().length === 0}
            onClick={() => void handleSaveApiKey()}
            className="rounded-lg bg-slate-800 hover:bg-slate-900 dark:bg-zinc-700 dark:hover:bg-zinc-600 px-3 py-1.5 text-xs font-medium text-white disabled:opacity-40 transition-colors"
          >
            Guardar clave
          </button>

          {keyStatus?.has_api_key ? (
            <button
              type="button"
              disabled={busyKey}
              onClick={() => void handleClearApiKey()}
              className="inline-flex items-center gap-1 rounded-lg border border-rose-200 dark:border-rose-900/70 bg-white dark:bg-zinc-900 px-2.5 py-1.5 text-xs font-medium text-rose-600 dark:text-rose-400 hover:bg-rose-50 dark:hover:bg-rose-950/50 disabled:opacity-40 transition-colors"
            >
              <Trash2 className="h-3.5 w-3.5" />
              <span>Eliminar clave</span>
            </button>
          ) : null}
        </div>
      </div>

      <label className="block space-y-1 text-xs">
        <span className="font-medium text-slate-700 dark:text-zinc-300">
          Instrucciones personalizadas para este modelo (lenguaje natural)
        </span>
        <textarea
          rows={2}
          value={provider.custom_instructions}
          onChange={(event) =>
            onChangeProvider({
              ...provider,
              custom_instructions: event.target.value,
            })
          }
          placeholder="Ej: Clasifica facturas por año/mes, agrupa trabajos universitarios por materia y conserva nombres descriptivos."
          className="w-full rounded-lg border border-slate-200 dark:border-zinc-700 bg-slate-50 dark:bg-zinc-950 px-3 py-2 text-xs text-slate-900 dark:text-zinc-100"
        />
      </label>
    </section>
  );
}
