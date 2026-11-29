use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use keplerfile_core::RulesConfig;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};
use tauri_plugin_updater::UpdaterExt;

use crate::commands::save_config;
use crate::error::IpcError;
use crate::lifecycle::emit_if_window_open;
use crate::state::AppState;

pub const EVENT_UPDATE_PROGRESS: &str = "keplerfile://update-progress";

const PROGRESS_EMIT_STEP_BYTES: u64 = 131_072;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateCheckResultDto {
    pub available: bool,
    pub current_version: String,
    pub version: Option<String>,
    pub notes: Option<String>,
    pub pub_date: Option<String>,
    pub ignored: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateProgressPayload {
    pub stage: String,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
}

#[tauri::command]
pub async fn check_for_updates(
    app: AppHandle,
    state: State<'_, AppState>,
    force: bool,
) -> Result<UpdateCheckResultDto, IpcError> {
    let current_version = app.package_info().version.to_string();
    let ignored_version = state.config.lock().await.ignored_update_version.clone();

    let updater = match app.updater() {
        Ok(u) => u,
        Err(err) => {
            if force {
                return Err(IpcError::new(
                    "UPDATE_CHECK_FAILED",
                    format!("No se pudo inicializar el verificador de actualizaciones: {err}"),
                ));
            }
            return Ok(UpdateCheckResultDto {
                available: false,
                current_version,
                version: None,
                notes: None,
                pub_date: None,
                ignored: false,
            });
        }
    };

    match updater.check().await {
        Ok(Some(update)) => {
            let is_ignored = ignored_version
                .as_deref()
                .is_some_and(|ignored| ignored == update.version);
            let dto = UpdateCheckResultDto {
                available: true,
                current_version,
                version: Some(update.version.clone()),
                notes: update.body.clone(),
                pub_date: update.date.map(|d| d.to_string()),
                ignored: is_ignored,
            };
            *state.pending_update.lock().await = Some(update);
            Ok(dto)
        }
        Ok(None) => {
            *state.pending_update.lock().await = None;
            Ok(UpdateCheckResultDto {
                available: false,
                current_version,
                version: None,
                notes: None,
                pub_date: None,
                ignored: false,
            })
        }
        Err(err) => {
            if force {
                Err(IpcError::new(
                    "UPDATE_CHECK_FAILED",
                    format!("No se pudo consultar actualizaciones en GitHub: {err}"),
                ))
            } else {
                Ok(UpdateCheckResultDto {
                    available: false,
                    current_version,
                    version: None,
                    notes: None,
                    pub_date: None,
                    ignored: false,
                })
            }
        }
    }
}

#[tauri::command]
pub async fn ignore_update_version(
    app: AppHandle,
    state: State<'_, AppState>,
    version: String,
) -> Result<RulesConfig, IpcError> {
    let trimmed = version.trim().to_owned();
    if trimmed.is_empty() {
        return Err(IpcError::new(
            "INVALID_VERSION",
            "La versión a ignorar no puede estar vacía.",
        ));
    }

    let mut updated_cfg = state.config.lock().await.clone();
    updated_cfg.ignored_update_version = Some(trimmed);
    save_config(app, state, updated_cfg).await
}

#[tauri::command]
pub async fn install_available_update(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), IpcError> {
    let cached = state.pending_update.lock().await.clone();
    let update = match cached {
        Some(u) => u,
        None => {
            let updater = app.updater().map_err(|err| {
                IpcError::new(
                    "UPDATE_INSTALL_FAILED",
                    format!("No se pudo inicializar el actualizador: {err}"),
                )
            })?;
            updater
                .check()
                .await
                .map_err(|err| {
                    IpcError::new(
                        "UPDATE_INSTALL_FAILED",
                        format!("No se pudo verificar la actualización: {err}"),
                    )
                })?
                .ok_or_else(|| {
                    IpcError::new(
                        "NO_PENDING_UPDATE",
                        "No hay ninguna actualización disponible para instalar.",
                    )
                })?
        }
    };

    let downloaded = Arc::new(AtomicU64::new(0));
    let last_emitted = Arc::new(AtomicU64::new(0));
    let app_chunk = app.clone();
    let downloaded_chunk = Arc::clone(&downloaded);
    let last_emitted_chunk = Arc::clone(&last_emitted);

    emit_if_window_open(
        &app,
        EVENT_UPDATE_PROGRESS,
        &UpdateProgressPayload {
            stage: "downloading".to_owned(),
            downloaded_bytes: 0,
            total_bytes: None,
        },
    );

    let app_finish = app.clone();
    let downloaded_finish = Arc::clone(&downloaded);

    let verified_bytes = update
        .download(
            move |chunk_len, total| {
                let current = downloaded_chunk
                    .fetch_add(chunk_len as u64, Ordering::Relaxed)
                    .saturating_add(chunk_len as u64);
                let prev = last_emitted_chunk.load(Ordering::Relaxed);
                if current.saturating_sub(prev) >= PROGRESS_EMIT_STEP_BYTES
                    || total.is_some_and(|t| current >= t)
                {
                    last_emitted_chunk.store(current, Ordering::Relaxed);
                    emit_if_window_open(
                        &app_chunk,
                        EVENT_UPDATE_PROGRESS,
                        &UpdateProgressPayload {
                            stage: "downloading".to_owned(),
                            downloaded_bytes: current,
                            total_bytes: total,
                        },
                    );
                }
            },
            move || {
                let total = downloaded_finish.load(Ordering::Relaxed);
                emit_if_window_open(
                    &app_finish,
                    EVENT_UPDATE_PROGRESS,
                    &UpdateProgressPayload {
                        stage: "verifying".to_owned(),
                        downloaded_bytes: total,
                        total_bytes: Some(total),
                    },
                );
            },
        )
        .await
        .map_err(|err| {
            IpcError::new(
                "UPDATE_INSTALL_FAILED",
                format!("La descarga o verificación de firma falló: {err}"),
            )
        })?;

    emit_if_window_open(
        &app,
        EVENT_UPDATE_PROGRESS,
        &UpdateProgressPayload {
            stage: "installing".to_owned(),
            downloaded_bytes: verified_bytes.len() as u64,
            total_bytes: Some(verified_bytes.len() as u64),
        },
    );

    let _ = state.watcher.shutdown().await;
    let _ = state.history.checkpoint_wal();
    state.explicit_exit.store(true, Ordering::SeqCst);

    if let Err(err) = update.install(&verified_bytes) {
        state.explicit_exit.store(false, Ordering::SeqCst);
        return Err(IpcError::new(
            "UPDATE_INSTALL_FAILED",
            format!("No se pudo lanzar el instalador de actualización: {err}"),
        ));
    }

    Ok(())
}
