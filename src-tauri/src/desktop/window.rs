use std::sync::Mutex;

use tauri::{AppHandle, Manager, WebviewWindow, Window};

use crate::{error::AppError, settings::SettingsRepository};

pub fn show_main_window(app: &AppHandle) -> Result<(), AppError> {
    let window = main_window(app)?;
    window
        .unminimize()
        .map_err(|_| AppError::DesktopIntegration)?;
    window.show().map_err(|_| AppError::DesktopIntegration)?;
    window.set_focus().map_err(|_| AppError::DesktopIntegration)
}

pub fn hide_main_window(app: &AppHandle) -> Result<(), AppError> {
    main_window(app)?
        .hide()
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
        let _ = window.hide();
    }
}

fn main_window(app: &AppHandle) -> Result<WebviewWindow, AppError> {
    app.get_webview_window("main")
        .ok_or(AppError::DesktopIntegration)
}
