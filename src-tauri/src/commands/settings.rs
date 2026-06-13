use std::sync::Mutex;

use tauri::{AppHandle, Emitter, State};

use crate::{
    error::{AppError, CommandError},
    settings::{AppSettings, SettingsRepository},
};

const SETTINGS_CHANGED: &str = "app://settings-changed";

#[tauri::command]
pub fn get_app_settings(
    repository: State<'_, Mutex<SettingsRepository>>,
) -> Result<AppSettings, CommandError> {
    let repository = repository.lock().map_err(|_| AppError::StateUnavailable)?;
    Ok(repository.get())
}

#[tauri::command]
pub fn update_app_settings(
    app: AppHandle,
    settings: AppSettings,
    repository: State<'_, Mutex<SettingsRepository>>,
) -> Result<AppSettings, CommandError> {
    let settings = {
        let mut repository = repository.lock().map_err(|_| AppError::StateUnavailable)?;
        repository.update(settings)?
    };

    app.emit(SETTINGS_CHANGED, &settings)
        .map_err(|_| AppError::StateUnavailable)?;
    Ok(settings)
}
