use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::TrayIconBuilder,
    App,
};

use crate::{
    commands::core::{run_from_app, CoreOperation},
    desktop::{hide_main_window, show_main_window},
    error::AppError,
};

const SHOW: &str = "show";
const HIDE: &str = "hide";
const START_CORE: &str = "start_core";
const STOP_CORE: &str = "stop_core";
const QUIT: &str = "quit";

pub fn setup_tray(app: &App) -> Result<(), AppError> {
    let show = MenuItem::with_id(app, SHOW, "显示 clashT", true, None::<&str>)
        .map_err(|_| AppError::DesktopIntegration)?;
    let hide = MenuItem::with_id(app, HIDE, "隐藏窗口", true, None::<&str>)
        .map_err(|_| AppError::DesktopIntegration)?;
    let start = MenuItem::with_id(app, START_CORE, "启动核心", true, None::<&str>)
        .map_err(|_| AppError::DesktopIntegration)?;
    let stop = MenuItem::with_id(app, STOP_CORE, "停止核心", true, None::<&str>)
        .map_err(|_| AppError::DesktopIntegration)?;
    let separator = PredefinedMenuItem::separator(app).map_err(|_| AppError::DesktopIntegration)?;
    let quit = MenuItem::with_id(app, QUIT, "退出 clashT", true, None::<&str>)
        .map_err(|_| AppError::DesktopIntegration)?;
    let menu = Menu::with_items(app, &[&show, &hide, &start, &stop, &separator, &quit])
        .map_err(|_| AppError::DesktopIntegration)?;

    let mut builder = TrayIconBuilder::with_id("main")
        .menu(&menu)
        .tooltip("clashT")
        .show_menu_on_left_click(true)
        .on_menu_event(|app, event| match event.id().as_ref() {
            SHOW => {
                let _ = show_main_window(app);
            }
            HIDE => {
                let _ = hide_main_window(app);
            }
            START_CORE => {
                let app = app.clone();
                tauri::async_runtime::spawn_blocking(move || {
                    let _ = run_from_app(&app, CoreOperation::Start);
                });
            }
            STOP_CORE => {
                let app = app.clone();
                tauri::async_runtime::spawn_blocking(move || {
                    let _ = run_from_app(&app, CoreOperation::Stop);
                });
            }
            QUIT => app.exit(0),
            _ => {}
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }

    builder
        .build(app)
        .map_err(|_| AppError::DesktopIntegration)?;
    Ok(())
}
