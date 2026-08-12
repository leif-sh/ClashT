use tauri::AppHandle;
use tauri_plugin_autostart::ManagerExt;

use crate::{
    autostart::{self, AutostartStatus},
    error::{AppError, CommandError},
};

#[tauri::command]
pub async fn get_autostart_status(app: AppHandle) -> Result<AutostartStatus, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let manager = app.autolaunch();
        autostart::get_status(&manager)
    })
    .await
    .map_err(|_| AppError::StateUnavailable)?
    .map_err(Into::into)
}

#[tauri::command]
pub async fn set_autostart_enabled(
    app: AppHandle,
    enabled: bool,
) -> Result<AutostartStatus, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let manager = app.autolaunch();
        autostart::set_enabled(&manager, enabled)
    })
    .await
    .map_err(|_| AppError::StateUnavailable)?
    .map_err(Into::into)
}
