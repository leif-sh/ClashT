use tauri::AppHandle;

use crate::{
    desktop::{hide_main_window, show_main_window},
    error::CommandError,
};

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
    app.exit(0);
}
