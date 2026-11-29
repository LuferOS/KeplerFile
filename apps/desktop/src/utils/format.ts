import type {
  CombinedPipeline,
  DateCriterion,
  DateFormatOption,
  ExclusionKind,
  HistoryStatus,
  OrganizationMode,
  OrganizationSettings,
  PlannedActionKind,
  RulesConfig,
  SkipReason,
  TopicFallbackStrategy,
} from "../types/ipc";

export const EMPTY_ORGANIZATION_SETTINGS: OrganizationSettings = {
  mode: "manual_rules",
  combined_pipeline: "manual_then_category",
  enable_content_scan: true,
  max_content_scan_mb: 15,
  date_format: "YYYY-MM",
  date_criterion: "modified",
  min_topic_group_size: 2,
  topic_fallback: "leave_untouched",
  categories: [],
};

export const EMPTY_CONFIG: RulesConfig = {
  schema_version: 2,
  global_paused: false,
  watched_folders: [],
  rules: [],
  global_exclusions: [],
  organization: EMPTY_ORGANIZATION_SETTINGS,
  debounce_ms: 400,
  confirm_before_apply: true,
};

export function formatBytes(bytes: number): string {
  if (bytes < 1024) {
    return `${bytes} B`;
  }
  const kb = bytes / 1024;
  if (kb < 1024) {
    return `${kb.toFixed(1)} KB`;
  }
  const mb = kb / 1024;
  if (mb < 1024) {
    return `${mb.toFixed(2)} MB`;
  }
  const gb = mb / 1024;
  return `${gb.toFixed(2)} GB`;
}

export function formatUnixTimestamp(unixSecs: number): string {
  if (!unixSecs) {
    return "—";
  }
  return new Intl.DateTimeFormat("es-ES", {
    dateStyle: "short",
    timeStyle: "medium",
  }).format(new Date(unixSecs * 1000));
}

export function basenameFromPath(fullPath: string): string {
  const normalized = fullPath.replace(/\\/g, "/");
  const idx = normalized.lastIndexOf("/");
  return idx >= 0 ? normalized.slice(idx + 1) : normalized;
}

export function directoryFromPath(fullPath: string): string {
  const normalized = fullPath.replace(/\\/g, "/");
  const idx = normalized.lastIndexOf("/");
  if (idx <= 0) {
    return fullPath;
  }
  return fullPath.slice(0, idx);
}

export function folderNameFromPath(fullPath: string): string {
  const trimmed = fullPath.replace(/[\\/]+$/, "");
  const name = basenameFromPath(trimmed);
  return name.length > 0 ? name : fullPath;
}

export function translateActionKind(kind: PlannedActionKind): string {
  switch (kind) {
    case "move":
      return "Mover";
    case "copy":
      return "Copiar";
    case "rename":
      return "Renombrar";
    case "trash":
      return "Papelera";
  }
}

export function translateHistoryStatus(status: HistoryStatus): string {
  switch (status) {
    case "applied":
      return "Aplicada";
    case "undone":
      return "Deshecha";
    case "manual_recycle_bin":
      return "En Papelera";
    case "failed":
      return "Fallida";
  }
}

export function translateExclusionKind(kind: ExclusionKind): string {
  switch (kind) {
    case "file":
      return "Archivo";
    case "directory":
      return "Subcarpeta";
    case "glob":
      return "Patrón glob";
  }
}

export function translateOrganizationMode(mode: OrganizationMode): string {
  switch (mode) {
    case "manual_rules":
      return "Solo reglas manuales";
    case "by_category":
      return "Por categorías inteligentes";
    case "by_date":
      return "Por fechas";
    case "by_topic_cluster":
      return "Agrupación por tema";
    case "combined":
      return "Modo combinado";
  }
}

export function translateCombinedPipeline(pipeline: CombinedPipeline): string {
  switch (pipeline) {
    case "manual_then_category":
      return "Reglas manuales → Categorías";
    case "manual_then_date":
      return "Reglas manuales → Fechas";
    case "manual_then_topic":
      return "Reglas manuales → Tema de documentos";
    case "category_then_date":
      return "Categoría → Fecha";
    case "topic_then_date":
      return "Tema de documentos → Fecha";
    case "manual_then_category_date":
      return "Reglas manuales → Categoría y Fecha";
    case "manual_then_topic_date":
      return "Reglas manuales → Tema y Fecha";
  }
}

export function translateDateFormat(fmt: DateFormatOption): string {
  switch (fmt) {
    case "YYYY":
      return "YYYY (ej. 2026)";
    case "YYYY-MM":
      return "YYYY-MM (ej. 2026-11)";
    case "YYYY/MM":
      return "YYYY/MM (ej. 2026/11)";
    case "YYYY/MM/DD":
      return "YYYY/MM/DD (ej. 2026/11/29)";
  }
}

export function translateDateCriterion(criterion: DateCriterion): string {
  switch (criterion) {
    case "modified":
      return "Fecha de modificación";
    case "created":
      return "Fecha de creación";
  }
}

export function translateTopicFallback(strategy: TopicFallbackStrategy): string {
  switch (strategy) {
    case "leave_untouched":
      return "Dejar sin mover";
    case "fallback_category":
      return "Clasificar por categoría";
    case "fallback_date":
      return "Organizar por fecha";
  }
}

export function translateSkipReason(reason: SkipReason): string {
  switch (reason.reason) {
    case "paused":
      return "Vigilancia pausada globalmente";
    case "folder_disabled":
      return "Carpeta desactivada";
    case "directory":
      return "Subdirectorio omitido";
    case "symlink_or_reparse_point":
      return "Enlace simbólico o reparse point omitido";
    case "temp_download_extension":
      return "Descarga temporal en progreso";
    case "excluded":
      return "Excluido";
    case "protected_source_path":
      return `Origen protegido: ${reason.detail}`;
    case "blocked_destination":
      return `Destino bloqueado: ${reason.detail}`;
    case "invalid_template_render":
      return `Plantilla inválida: ${reason.detail}`;
    case "no_matching_rule":
      return "Sin reglas coincidentes";
    case "destination_unchanged":
      return "El archivo ya está en la ruta destino";
  }
}

export function renderTemplatePreview(
  template: string,
  sampleFileName = "Factura_Marzo.pdf",
  date = new Date()
): { preview: string; error: string | null } {
  const trimmed = template.trim();
  if (!trimmed) {
    return { preview: "", error: "La plantilla no puede estar vacía." };
  }

  const dotIdx = sampleFileName.lastIndexOf(".");
  const stem = dotIdx > 0 ? sampleFileName.slice(0, dotIdx) : sampleFileName;
  const ext = dotIdx > 0 ? sampleFileName.slice(dotIdx + 1) : "";

  const year = String(date.getFullYear()).padStart(4, "0");
  const month = String(date.getMonth() + 1).padStart(2, "0");
  const day = String(date.getDate()).padStart(2, "0");

  const tokenMatches = trimmed.match(/\{[^}]*\}/g) ?? [];
  const allowed = new Set(["{year}", "{month}", "{day}", "{name}", "{ext}"]);
  for (const token of tokenMatches) {
    if (!allowed.has(token)) {
      return { preview: "", error: `Marcador desconocido: ${token}` };
    }
  }

  let openBalance = 0;
  for (const ch of trimmed) {
    if (ch === "{") {
      openBalance += 1;
      if (openBalance > 1) {
        return { preview: "", error: "No se permiten llaves anidadas '{'." };
      }
    } else if (ch === "}") {
      openBalance -= 1;
      if (openBalance < 0) {
        return { preview: "", error: "Llave de cierre '}' sin apertura." };
      }
    }
  }
  if (openBalance !== 0) {
    return { preview: "", error: "Llave de apertura '{' sin cierre." };
  }

  let rendered = trimmed
    .replaceAll("{year}", year)
    .replaceAll("{month}", month)
    .replaceAll("{day}", day)
    .replaceAll("{name}", stem);

  if (ext === "") {
    rendered = rendered.replaceAll(".{ext}", "").replaceAll("{ext}", "");
  } else {
    rendered = rendered.replaceAll("{ext}", ext);
  }

  rendered = rendered.replace(/[. ]+$/, "");
  return { preview: rendered, error: null };
}

export function renderDestinationPreview(
  destinationDir: string,
  sampleFileName = "Factura_Marzo.pdf",
  date = new Date()
): string {
  const dotIdx = sampleFileName.lastIndexOf(".");
  const stem = dotIdx > 0 ? sampleFileName.slice(0, dotIdx) : sampleFileName;
  const ext = dotIdx > 0 ? sampleFileName.slice(dotIdx + 1) : "";
  const year = String(date.getFullYear()).padStart(4, "0");
  const month = String(date.getMonth() + 1).padStart(2, "0");
  const day = String(date.getDate()).padStart(2, "0");

  return destinationDir
    .replaceAll("{year}", year)
    .replaceAll("{month}", month)
    .replaceAll("{day}", day)
    .replaceAll("{name}", stem)
    .replaceAll("{ext}", ext);
}
