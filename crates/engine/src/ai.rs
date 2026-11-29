use std::error::Error as StdError;
use std::time::Duration;

use keplerfile_core::{
    AiAnalystSummary, AiPipelineMode, AiProposalItem, AiProviderConfig, AiProviderKind, AiSettings,
    AiSlot, FileSnapshot, RulesConfig, WatchedFolder,
};
use reqwest::Client;
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Value};

use crate::error::EngineError;
use crate::secrets::SecretProvider;

const DEFAULT_GEMINI_BASE_URL: &str = "https://generativelanguage.googleapis.com";
const DEFAULT_OPENAI_BASE_URL: &str = "https://api.openai.com/v1";

#[derive(Debug, Clone, Serialize)]
struct AiFilePromptItem {
    source_path: String,
    file_name: String,
    extension: String,
    size_bytes: u64,
    modified_unix_secs: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    content_excerpt: Option<String>,
}

pub async fn run_ai_pipeline(
    config: &RulesConfig,
    folder: &WatchedFolder,
    candidates: &[FileSnapshot],
    existing_subfolders: &[String],
    secrets: &dyn SecretProvider,
) -> Result<Vec<AiProposalItem>, EngineError> {
    if !config.ai.enabled {
        return Err(EngineError::Ai(
            "la organización con IA no está habilitada en la configuración".to_owned(),
        ));
    }
    if candidates.is_empty() {
        return Ok(Vec::new());
    }

    let file_items = build_prompt_files(candidates, &config.ai);

    match config.ai.pipeline_mode {
        AiPipelineMode::SingleStage => {
            let client = build_http_client(config.ai.timeout_secs, &config.ai.primary_provider)?;
            let api_key = resolve_api_key(&config.ai.primary_provider, AiSlot::Primary, secrets)?;
            run_single_stage_request(
                &client,
                &config.ai.primary_provider,
                api_key.as_deref(),
                folder,
                &file_items,
                existing_subfolders,
            )
            .await
        }
        AiPipelineMode::DualStage => {
            let primary_client =
                build_http_client(config.ai.timeout_secs, &config.ai.primary_provider)?;
            let primary_key =
                resolve_api_key(&config.ai.primary_provider, AiSlot::Primary, secrets)?;
            let summaries = run_analyst_stage_request(
                &primary_client,
                &config.ai.primary_provider,
                primary_key.as_deref(),
                folder,
                &file_items,
            )
            .await?;

            let (secondary_slot, secondary_provider) = match config.ai.secondary_provider.as_ref() {
                Some(sec) => (AiSlot::Secondary, sec),
                None => (AiSlot::Primary, &config.ai.primary_provider),
            };
            let secondary_client = build_http_client(config.ai.timeout_secs, secondary_provider)?;
            let secondary_key = resolve_api_key(secondary_provider, secondary_slot, secrets)?;
            run_organizer_stage_request(
                &secondary_client,
                secondary_provider,
                secondary_key.as_deref(),
                folder,
                &summaries,
                existing_subfolders,
            )
            .await
        }
    }
}

pub async fn test_ai_connection(
    ai: &AiSettings,
    slot: AiSlot,
    secrets: &dyn SecretProvider,
) -> Result<String, EngineError> {
    let provider = match slot {
        AiSlot::Primary => &ai.primary_provider,
        AiSlot::Secondary => ai.secondary_provider.as_ref().ok_or_else(|| {
            EngineError::Ai("no hay un proveedor secundario configurado".to_owned())
        })?,
    };

    if provider.model.trim().is_empty() {
        return Err(EngineError::Ai(
            "el nombre del modelo no puede estar vacío".to_owned(),
        ));
    }
    if matches!(provider.provider_kind, AiProviderKind::OpenAiCompatible)
        && provider.base_url.trim().is_empty()
    {
        return Err(EngineError::Ai(
            "el endpoint OpenAI-compatible requiere una URL base".to_owned(),
        ));
    }

    let api_key = resolve_api_key(provider, slot, secrets)?;
    let timeout = ai.timeout_secs.clamp(5, 30);
    let client = build_http_client(timeout, provider)?;

    let raw_text = send_provider_json_prompt(
        &client,
        provider,
        api_key.as_deref(),
        "Responde únicamente con JSON válido.",
        r#"Responde exactamente con {"status":"ok"}"#,
    )
    .await?;

    let value: Value = parse_json_payload(&raw_text)?;
    if !value.is_object() && !value.is_array() {
        return Err(EngineError::Ai(
            "el modelo no devolvió una estructura JSON válida".to_owned(),
        ));
    }

    Ok(format!("Conexión verificada con {}", provider.model.trim()))
}

fn build_http_client(
    timeout_secs: u64,
    provider: &AiProviderConfig,
) -> Result<Client, EngineError> {
    let mut builder = Client::builder()
        .timeout(Duration::from_secs(timeout_secs.clamp(5, 180)))
        .user_agent("KeplerFile/1.2.0");
    if is_loopback_url(&provider.base_url) {
        builder = builder.no_proxy();
    }
    builder
        .build()
        .map_err(|err| EngineError::Ai(format!("no se pudo inicializar el cliente HTTP: {err}")))
}

fn is_loopback_url(base_url: &str) -> bool {
    let trimmed = base_url.trim().to_ascii_lowercase();
    trimmed.starts_with("http://127.0.0.1")
        || trimmed.starts_with("https://127.0.0.1")
        || trimmed.starts_with("http://localhost")
        || trimmed.starts_with("https://localhost")
        || trimmed.starts_with("http://[::1]")
        || trimmed.starts_with("https://[::1]")
}

fn format_http_error(prefix: &str, err: &reqwest::Error) -> EngineError {
    let mut detail = err.to_string();
    let mut current: Option<&dyn StdError> = err.source();
    while let Some(cause) = current {
        detail.push_str(": ");
        detail.push_str(&cause.to_string());
        current = cause.source();
    }
    EngineError::Ai(format!("{prefix}: {detail}"))
}

fn resolve_api_key(
    provider: &AiProviderConfig,
    slot: AiSlot,
    secrets: &dyn SecretProvider,
) -> Result<Option<String>, EngineError> {
    let key = secrets.get_ai_api_key(slot)?;
    match provider.provider_kind {
        AiProviderKind::Gemini | AiProviderKind::OpenAi => {
            if key.as_ref().is_some_and(|k| !k.trim().is_empty()) {
                Ok(key)
            } else {
                let slot_label = match slot {
                    AiSlot::Primary => "IA principal",
                    AiSlot::Secondary => "IA secundaria",
                };
                Err(EngineError::SecretStore(format!(
                    "falta configurar la clave API para {slot_label}"
                )))
            }
        }
        AiProviderKind::OpenAiCompatible => Ok(key),
    }
}

fn build_prompt_files(candidates: &[FileSnapshot], ai: &AiSettings) -> Vec<AiFilePromptItem> {
    candidates
        .iter()
        .take(ai.max_files_per_batch)
        .map(|file| {
            let content_excerpt = if ai.send_document_content {
                file.content_preview
                    .as_deref()
                    .map(|text| clip_chars(text, ai.max_chars_per_file))
                    .filter(|s| !s.is_empty())
            } else {
                None
            };
            let ext = file
                .path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_owned();
            AiFilePromptItem {
                source_path: file.path.to_string_lossy().into_owned(),
                file_name: file.file_name.to_string_lossy().into_owned(),
                extension: ext,
                size_bytes: file.size_bytes,
                modified_unix_secs: file.modified_unix_secs,
                content_excerpt,
            }
        })
        .collect()
}

fn clip_chars(text: &str, max_chars: usize) -> String {
    text.chars()
        .take(max_chars)
        .collect::<String>()
        .trim()
        .to_owned()
}

async fn run_single_stage_request(
    client: &Client,
    provider: &AiProviderConfig,
    api_key: Option<&str>,
    folder: &WatchedFolder,
    files: &[AiFilePromptItem],
    existing_subfolders: &[String],
) -> Result<Vec<AiProposalItem>, EngineError> {
    let custom = if provider.custom_instructions.trim().is_empty() {
        "Ninguna instrucción adicional."
    } else {
        provider.custom_instructions.trim()
    };

    let system_prompt = "Eres un organizador de archivos para Windows. Devuelve únicamente un arreglo JSON válido sin markdown ni explicaciones. Cada objeto debe tener: source_path (string exacto recibido), target_subfolder (ruta relativa limpia dentro de la carpeta vigilada, usando '/' como separador, sin unidades de disco ni '..'), suggested_filename (string opcional solo si conviene limpiar el nombre manteniendo la extensión original, o null) y reason (motivo breve en español, max 60 caracteres).";

    let payload = json!({
        "watched_folder_name": folder.name,
        "existing_subfolders": existing_subfolders,
        "custom_instructions": custom,
        "files": files,
    });
    let user_prompt = serialize_prompt(&payload)?;

    let raw =
        send_provider_json_prompt(client, provider, api_key, system_prompt, &user_prompt).await?;
    parse_json_list_payload::<AiProposalItem>(&raw)
}

async fn run_analyst_stage_request(
    client: &Client,
    provider: &AiProviderConfig,
    api_key: Option<&str>,
    folder: &WatchedFolder,
    files: &[AiFilePromptItem],
) -> Result<Vec<AiAnalystSummary>, EngineError> {
    let custom = if provider.custom_instructions.trim().is_empty() {
        "Resume tema y categoría de cada archivo con precisión."
    } else {
        provider.custom_instructions.trim()
    };

    let system_prompt = "Eres el Agente Analista (Etapa 1 de 2). Analiza nombre y contenido de cada archivo y devuelve únicamente un arreglo JSON válido donde cada objeto tiene: source_path (string exacto recibido), topic (tema corto), summary (resumen de 1 frase), category (categoría general) y suggested_filename (string opcional o null).";

    let payload = json!({
        "watched_folder_name": folder.name,
        "analyst_instructions": custom,
        "files": files,
    });
    let user_prompt = serialize_prompt(&payload)?;

    let raw =
        send_provider_json_prompt(client, provider, api_key, system_prompt, &user_prompt).await?;
    parse_json_list_payload::<AiAnalystSummary>(&raw)
}

async fn run_organizer_stage_request(
    client: &Client,
    provider: &AiProviderConfig,
    api_key: Option<&str>,
    folder: &WatchedFolder,
    summaries: &[AiAnalystSummary],
    existing_subfolders: &[String],
) -> Result<Vec<AiProposalItem>, EngineError> {
    let custom = if provider.custom_instructions.trim().is_empty() {
        "Agrupa archivos relacionados en subcarpetas claras reutilizando las existentes cuando encajen."
    } else {
        provider.custom_instructions.trim()
    };

    let system_prompt = "Eres el Agente Organizador (Etapa 2 de 2). Recibes resúmenes generados por la IA analista y subcarpetas actuales. Devuelve únicamente un arreglo JSON válido donde cada objeto tiene: source_path (exacto del resumen), target_subfolder (ruta relativa limpia dentro de la carpeta vigilada sin '..' ni letras de unidad), suggested_filename (string opcional o null) y reason (motivo breve en español).";

    let payload = json!({
        "watched_folder_name": folder.name,
        "existing_subfolders": existing_subfolders,
        "organizer_instructions": custom,
        "analyst_summaries": summaries,
    });
    let user_prompt = serialize_prompt(&payload)?;

    let raw =
        send_provider_json_prompt(client, provider, api_key, system_prompt, &user_prompt).await?;
    parse_json_list_payload::<AiProposalItem>(&raw)
}

fn serialize_prompt(payload: &Value) -> Result<String, EngineError> {
    serde_json::to_string(payload)
        .map_err(|err| EngineError::Ai(format!("no se pudo serializar la solicitud de IA: {err}")))
}

async fn send_provider_json_prompt(
    client: &Client,
    provider: &AiProviderConfig,
    api_key: Option<&str>,
    system_prompt: &str,
    user_prompt: &str,
) -> Result<String, EngineError> {
    match provider.provider_kind {
        AiProviderKind::Gemini => {
            send_gemini_request(client, provider, api_key, system_prompt, user_prompt).await
        }
        AiProviderKind::OpenAi | AiProviderKind::OpenAiCompatible => {
            send_openai_style_request(client, provider, api_key, system_prompt, user_prompt).await
        }
    }
}

async fn send_gemini_request(
    client: &Client,
    provider: &AiProviderConfig,
    api_key: Option<&str>,
    system_prompt: &str,
    user_prompt: &str,
) -> Result<String, EngineError> {
    let key =
        api_key.ok_or_else(|| EngineError::SecretStore("falta clave API de Gemini".to_owned()))?;
    let base = if provider.base_url.trim().is_empty() {
        DEFAULT_GEMINI_BASE_URL
    } else {
        provider.base_url.trim()
    }
    .trim_end_matches('/');

    let url = format!(
        "{base}/v1beta/models/{}:generateContent",
        provider.model.trim()
    );
    let body = json!({
        "system_instruction": {
            "parts": [{ "text": system_prompt }]
        },
        "contents": [{
            "role": "user",
            "parts": [{ "text": user_prompt }]
        }],
        "generationConfig": {
            "responseMimeType": "application/json",
            "temperature": 0.1
        }
    });

    let response = client
        .post(url)
        .header("x-goog-api-key", key)
        .json(&body)
        .send()
        .await
        .map_err(|err| format_http_error("error de red al llamar a Gemini", &err))?;

    let status = response.status();
    let raw_body = response
        .text()
        .await
        .map_err(|err| EngineError::Ai(format!("error leyendo respuesta de Gemini: {err}")))?;

    if !status.is_success() {
        return Err(EngineError::Ai(format!(
            "Gemini respondió HTTP {}: {}",
            status.as_u16(),
            clip_chars(&raw_body, 200)
        )));
    }

    let parsed: Value = serde_json::from_str(&raw_body)
        .map_err(|err| EngineError::Ai(format!("respuesta JSON inválida de Gemini: {err}")))?;

    let parts = parsed
        .get("candidates")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|cand| cand.get("content"))
        .and_then(|content| content.get("parts"))
        .and_then(Value::as_array)
        .ok_or_else(|| EngineError::Ai("Gemini no devolvió contenido en candidates".to_owned()))?;

    let mut combined = String::new();
    for part in parts {
        let is_thought = part
            .get("thought")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if is_thought {
            continue;
        }
        if let Some(text) = part.get("text").and_then(Value::as_str) {
            combined.push_str(text);
        }
    }

    if combined.trim().is_empty() {
        return Err(EngineError::Ai(
            "Gemini devolvió una respuesta vacía".to_owned(),
        ));
    }

    Ok(combined)
}

async fn send_openai_style_request(
    client: &Client,
    provider: &AiProviderConfig,
    api_key: Option<&str>,
    system_prompt: &str,
    user_prompt: &str,
) -> Result<String, EngineError> {
    let base = if provider.base_url.trim().is_empty() {
        match provider.provider_kind {
            AiProviderKind::OpenAi => DEFAULT_OPENAI_BASE_URL,
            AiProviderKind::OpenAiCompatible => {
                return Err(EngineError::Ai(
                    "el endpoint OpenAI-compatible no puede tener URL base vacía".to_owned(),
                ));
            }
            AiProviderKind::Gemini => DEFAULT_GEMINI_BASE_URL,
        }
    } else {
        provider.base_url.trim()
    }
    .trim_end_matches('/');

    let url = if base.ends_with("/chat/completions") {
        base.to_owned()
    } else {
        format!("{base}/chat/completions")
    };

    let body = json!({
        "model": provider.model.trim(),
        "temperature": 0.1,
        "messages": [
            { "role": "system", "content": system_prompt },
            { "role": "user", "content": user_prompt }
        ]
    });

    let mut request = client.post(url).json(&body);
    if let Some(key) = api_key {
        let trimmed = key.trim();
        if !trimmed.is_empty() {
            request = request.bearer_auth(trimmed);
        }
    }

    let response = request
        .send()
        .await
        .map_err(|err| format_http_error("error de red al llamar al modelo", &err))?;

    let status = response.status();
    let raw_body = response
        .text()
        .await
        .map_err(|err| EngineError::Ai(format!("error leyendo respuesta del modelo: {err}")))?;

    if !status.is_success() {
        return Err(EngineError::Ai(format!(
            "el proveedor respondió HTTP {}: {}",
            status.as_u16(),
            clip_chars(&raw_body, 200)
        )));
    }

    let parsed: Value = serde_json::from_str(&raw_body)
        .map_err(|err| EngineError::Ai(format!("respuesta JSON inválida del modelo: {err}")))?;

    let content_value = parsed
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|choices| choices.first())
        .and_then(|first| first.get("message"))
        .and_then(|msg| msg.get("content"))
        .ok_or_else(|| {
            EngineError::Ai("la respuesta no contiene choices[0].message.content".to_owned())
        })?;

    let extracted = match content_value {
        Value::String(text) => text.clone(),
        Value::Array(parts) => {
            let mut acc = String::new();
            for part in parts {
                if let Some(text) = part.get("text").and_then(Value::as_str) {
                    acc.push_str(text);
                }
            }
            acc
        }
        _ => String::new(),
    };

    if extracted.trim().is_empty() {
        return Err(EngineError::Ai(
            "el proveedor devolvió un contenido vacío".to_owned(),
        ));
    }

    Ok(extracted)
}

pub fn parse_json_list_payload<T: DeserializeOwned>(raw: &str) -> Result<Vec<T>, EngineError> {
    let value: Value = parse_json_payload(raw)?;
    match value {
        Value::Array(items) => serde_json::from_value(Value::Array(items)).map_err(|err| {
            EngineError::Ai(format!(
                "el arreglo JSON de la IA no coincide con el esquema: {err}"
            ))
        }),
        Value::Object(map) => {
            for preferred_key in ["proposals", "summaries", "items", "files", "results"] {
                if let Some(val) = map.get(preferred_key) {
                    if val.is_array() {
                        return serde_json::from_value(val.clone()).map_err(|err| {
                            EngineError::Ai(format!(
                                "la clave '{preferred_key}' de la IA no coincide con el esquema: {err}"
                            ))
                        });
                    }
                }
            }
            for val in map.values() {
                if val.is_array() {
                    return serde_json::from_value(val.clone()).map_err(|err| {
                        EngineError::Ai(format!(
                            "el listado JSON de la IA no coincide con el esquema: {err}"
                        ))
                    });
                }
            }
            Err(EngineError::Ai(
                "el objeto JSON de la IA no contiene una lista de resultados".to_owned(),
            ))
        }
        _ => Err(EngineError::Ai(
            "la IA devolvió un JSON que no es ni arreglo ni objeto".to_owned(),
        )),
    }
}

pub fn parse_json_payload<T: DeserializeOwned>(raw: &str) -> Result<T, EngineError> {
    let cleaned = strip_markdown_fences(raw);
    if let Ok(parsed) = serde_json::from_str::<T>(cleaned) {
        return Ok(parsed);
    }

    if let Some(bracket_slice) = extract_delimited_json(cleaned) {
        if let Ok(parsed) = serde_json::from_str::<T>(bracket_slice) {
            return Ok(parsed);
        }
    }

    serde_json::from_str::<T>(cleaned)
        .map_err(|err| EngineError::Ai(format!("no se pudo interpretar el JSON de la IA: {err}")))
}

fn strip_markdown_fences(raw: &str) -> &str {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("```") {
        let without_lang = if let Some(newline_pos) = rest.find('\n') {
            &rest[newline_pos + 1..]
        } else {
            rest
        };
        let without_end = without_lang
            .trim()
            .strip_suffix("```")
            .unwrap_or(without_lang);
        return without_end.trim();
    }
    trimmed
}

fn extract_delimited_json(input: &str) -> Option<&str> {
    let first_arr = input.find('[');
    let first_obj = input.find('{');
    match (first_arr, first_obj) {
        (Some(a), Some(o)) => {
            if a < o {
                let last_arr = input.rfind(']')?;
                (last_arr >= a).then(|| &input[a..=last_arr])
            } else {
                let last_obj = input.rfind('}')?;
                (last_obj >= o).then(|| &input[o..=last_obj])
            }
        }
        (Some(a), None) => {
            let last_arr = input.rfind(']')?;
            (last_arr >= a).then(|| &input[a..=last_arr])
        }
        (None, Some(o)) => {
            let last_obj = input.rfind('}')?;
            (last_obj >= o).then(|| &input[o..=last_obj])
        }
        (None, None) => None,
    }
}
