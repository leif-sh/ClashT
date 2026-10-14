use std::sync::Mutex;

use tauri::{AppHandle, Emitter, Manager, WebviewWindow, Window};

use crate::{error::AppError, settings::SettingsRepository};

pub fn show_main_window(app: &AppHandle) -> Result<(), AppError> {
    let window = main_window(app)?;
    window
        .unminimize()
        .map_err(|_| AppError::DesktopIntegration)?;
    window.show().map_err(|_| AppError::DesktopIntegration)?;
    window
        .set_focus()
        .map_err(|_| AppError::DesktopIntegration)?;
    emit_window_visibility(app)
}

pub fn hide_main_window(app: &AppHandle) -> Result<(), AppError> {
    main_window(app)?
        .hide()
        .map_err(|_| AppError::DesktopIntegration)?;
    emit_window_visibility(app)
}

pub(crate) fn window_visibility(app: &AppHandle) -> Result<bool, AppError> {
    let window = main_window(app)?;
    Ok(window
        .is_visible()
        .map_err(|_| AppError::DesktopIntegration)?
        && !window
            .is_minimized()
            .map_err(|_| AppError::DesktopIntegration)?)
}

pub(crate) fn emit_window_visibility(app: &AppHandle) -> Result<(), AppError> {
    app.emit("app://window-visibility-changed", window_visibility(app)?)
        .map_err(|_| AppError::DesktopIntegration)
}

pub fn handle_close_request(window: &Window, api: &tauri::CloseRequestApi) {
    let close_to_tray = window
        .app_handle()
        .try_state::<Mutex<SettingsRepository>>()
        .and_then(|repository| {
            repository
                .lock()
                .ok()
                .map(|settings| settings.get().close_to_tray)
        })
        .unwrap_or(false);

    if close_to_tray {
        api.prevent_close();
        let _ = hide_main_window(window.app_handle());
    }
}

fn main_window(app: &AppHandle) -> Result<WebviewWindow, AppError> {
    app.get_webview_window("main")
        .ok_or(AppError::DesktopIntegration)
}
