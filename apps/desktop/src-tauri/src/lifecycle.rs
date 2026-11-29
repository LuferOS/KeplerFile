use std::sync::atomic::Ordering;

use keplerfile_engine::{save_rules_config, EngineEvent};
use serde::Serialize;
use tauri::image::Image;
use tauri::menu::{MenuBuilder, MenuItemBuilder, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{
    AppHandle, Emitter, Manager, RunEvent, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
    WindowEvent,
};

use crate::state::AppState;

pub const EVENT_STATUS_CHANGED: &str = "keplerfile://status-changed";
pub const EVENT_HISTORY_UPDATED: &str = "keplerfile://history-updated";
pub const EVENT_OPEN_DRY_RUN: &str = "keplerfile://open-dry-run";

#[derive(Debug, Clone, Serialize)]
pub struct StatusChangedPayload {
    pub global_paused: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct HistoryUpdatedPayload {
    pub reason: String,
}

pub fn open_or_focus_main_window(app: &AppHandle) -> Result<WebviewWindow, tauri::Error> {
    if let Some(window) = app.get_webview_window("main") {
        if window.show().is_ok() {
            let _ = window.unminimize();
            let _ = window.set_focus();
            return Ok(window);
        }
    }

    WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
        .title("KeplerFile")
        .inner_size(1200.0, 780.0)
        .min_inner_size(940.0, 620.0)
        .center()
        .build()
}

pub fn emit_if_window_open<S: Serialize + Clone>(app: &AppHandle, event: &str, payload: &S) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.emit(event, payload);
    }
}

pub fn update_tray_pause_label(state: &AppState, paused: bool) {
    state.is_paused.store(paused, Ordering::SeqCst);
    let label = if paused {
        "Reanudar vigilancia"
    } else {
        "Pausar vigilancia"
    };
    if let Ok(guard) = state.tray_toggle_item.lock() {
        if let Some(item) = guard.as_ref() {
            let _ = item.set_text(label);
        }
    }
}

pub fn setup_tray(app: &AppHandle, initial_paused: bool) -> Result<(), tauri::Error> {
    let open_item = MenuItemBuilder::with_id("open", "Abrir KeplerFile").build(app)?;
    let pause_label = if initial_paused {
        "Reanudar vigilancia"
    } else {
        "Pausar vigilancia"
    };
    let toggle_pause_item = MenuItemBuilder::with_id("toggle_pause", pause_label).build(app)?;
    let dry_run_item =
        MenuItemBuilder::with_id("quick_dry_run", "Ejecutar simulación rápida").build(app)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let quit_item = MenuItemBuilder::with_id("quit", "Salir completamente").build(app)?;

    if let Some(state) = app.try_state::<AppState>() {
        if let Ok(mut guard) = state.tray_toggle_item.lock() {
            *guard = Some(toggle_pause_item.clone());
        }
    }

    let menu = MenuBuilder::new(app)
        .items(&[
            &open_item,
            &toggle_pause_item,
            &dry_run_item,
            &separator,
            &quit_item,
        ])
        .build()?;

    let icon = Image::from_bytes(include_bytes!("../icons/32x32.png"))?;

    TrayIconBuilder::with_id("keplerfile-tray")
        .icon(icon)
        .tooltip("KeplerFile")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app_handle, event| match event.id().as_ref() {
            "open" => {
                let _ = open_or_focus_main_window(app_handle);
            }
            "toggle_pause" => {
                let handle = app_handle.clone();
                tauri::async_runtime::spawn(async move {
                    let Some(state) = handle.try_state::<AppState>() else {
                        return;
                    };
                    let target_paused = !state.is_paused.load(Ordering::SeqCst);
                    if state.watcher.set_paused(target_paused).await.is_ok() {
                        let mut cfg = state.config.lock().await;
                        cfg.global_paused = target_paused;
                        let _ = save_rules_config(&state.data_paths.rules_path, &cfg);
                        update_tray_pause_label(&state, target_paused);
                        emit_if_window_open(
                            &handle,
                            EVENT_STATUS_CHANGED,
                            &StatusChangedPayload {
                                global_paused: target_paused,
                            },
                        );
                    }
                });
            }
            "quick_dry_run" => {
                if let Some(state) = app_handle.try_state::<AppState>() {
                    state.pending_open_dry_run.store(true, Ordering::SeqCst);
                }
                let _ = open_or_focus_main_window(app_handle);
                emit_if_window_open(app_handle, EVENT_OPEN_DRY_RUN, &());
            }
            "quit" => {
                if let Some(state) = app_handle.try_state::<AppState>() {
                    state.explicit_exit.store(true, Ordering::SeqCst);
                    let watcher = state.watcher.clone();
                    let history = state.history.clone();
                    tauri::async_runtime::block_on(async move {
                        let _ = watcher.shutdown().await;
                    });
                    let _ = history.checkpoint_wal();
                }
                app_handle.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let _ = open_or_focus_main_window(tray.app_handle());
            }
        })
        .build(app)?;

    Ok(())
}

pub fn spawn_engine_event_forwarder(app: AppHandle) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let mut rx = state.watcher.subscribe();

    tauri::async_runtime::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(EngineEvent::BatchExecuted(_)) | Ok(EngineEvent::RescanCompleted { .. }) => {
                    emit_if_window_open(
                        &app,
                        EVENT_HISTORY_UPDATED,
                        &HistoryUpdatedPayload {
                            reason: "engine_batch".to_owned(),
                        },
                    );
                    if let Some(st) = app.try_state::<AppState>() {
                        emit_if_window_open(
                            &app,
                            EVENT_STATUS_CHANGED,
                            &StatusChangedPayload {
                                global_paused: st.is_paused.load(Ordering::SeqCst),
                            },
                        );
                    }
                }
                Ok(EngineEvent::PausedChanged { paused }) => {
                    if let Some(st) = app.try_state::<AppState>() {
                        update_tray_pause_label(&st, paused);
                    }
                    emit_if_window_open(
                        &app,
                        EVENT_STATUS_CHANGED,
                        &StatusChangedPayload {
                            global_paused: paused,
                        },
                    );
                }
                Ok(EngineEvent::ConfigReloaded) => {
                    if let Some(st) = app.try_state::<AppState>() {
                        emit_if_window_open(
                            &app,
                            EVENT_STATUS_CHANGED,
                            &StatusChangedPayload {
                                global_paused: st.is_paused.load(Ordering::SeqCst),
                            },
                        );
                    }
                }
                Ok(_) => {}
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    });
}

pub fn handle_window_event(window: &tauri::Window, event: &WindowEvent) {
    if window.label() == "main" {
        if let WindowEvent::CloseRequested { api, .. } = event {
            api.prevent_close();
            let _ = window.destroy();
        }
    }
}

pub fn handle_run_event(app_handle: &AppHandle, event: RunEvent) {
    if let RunEvent::ExitRequested { api, .. } = event {
        let should_exit = app_handle
            .try_state::<AppState>()
            .is_some_and(|state| state.explicit_exit.load(Ordering::SeqCst));
        if !should_exit {
            api.prevent_exit();
        }
    }
}
