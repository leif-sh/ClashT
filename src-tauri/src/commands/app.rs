use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::security::ControllerSecret;

#[derive(Debug, Serialize)]
pub struct AppInfo {
    pub name: &'static str,
    pub version: &'static str,
    pub stage: &'static str,
    pub core_installed: bool,
    pub controller_secret_ready: bool,
}

#[tauri::command]
pub fn get_app_info(app: AppHandle, secret: State<'_, ControllerSecret>) -> AppInfo {
    let core_installed = app
        .path()
        .resource_dir()
        .ok()
        .is_some_and(|directory| directory.join("mihomo.exe").is_file());
    build_app_info(core_installed, !secret.value().is_empty())
}

fn build_app_info(core_installed: bool, controller_secret_ready: bool) -> AppInfo {
    AppInfo {
        name: "clashT",
        version: env!("CARGO_PKG_VERSION"),
        stage: "stage_6",
        core_installed,
        controller_secret_ready,
    }
}

#[cfg(test)]
mod tests {
    use super::build_app_info;

    #[test]
    fn reports_the_current_application_stage() {
        let info = build_app_info(false, true);

        assert_eq!(info.name, "clashT");
        assert_eq!(info.stage, "stage_6");
        assert!(!info.core_installed);
        assert!(info.controller_secret_ready);
    }
}
