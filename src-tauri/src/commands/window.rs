use tauri::AppHandle;

use crate::{
    desktop::{hide_main_window, show_main_window},
    error::CommandError,
    shutdown::request_app_exit,
};

#[tauri::command]
pub fn get_window_visibility(app: AppHandle) -> Result<bool, CommandError> {
    crate::desktop::window_visibility(&app).map_err(Into::into)
}

#[tauri::command]
pub fn show_main(app: AppHandle) -> Result<(), CommandError> {
    show_main_window(&app).map_err(Into::into)
}

#[tauri::command]
pub fn hide_main(app: AppHandle) -> Result<(), CommandError> {
    hide_main_window(&app).map_err(Into::into)
}

#[tauri::command]
pub fn quit_app(app: AppHandle) {
    request_app_exit(&app);
}
