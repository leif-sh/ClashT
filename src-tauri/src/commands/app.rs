use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::security::ControllerSecret;

#[derive(Debug, Serialize)]
pub struct SystemInfo {
    pub name: &'static str,
    pub version: Option<String>,
    pub architecture: &'static str,
}

#[derive(Debug, Serialize)]
pub struct AppInfo {
    pub name: &'static str,
    pub version: &'static str,
    pub stage: &'static str,
    pub core_installed: bool,
    pub core_version: Option<String>,
    pub system: SystemInfo,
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
        core_version: locked_core_version(),
        system: SystemInfo {
            name: std::env::consts::OS,
            version: system_version(),
            architecture: std::env::consts::ARCH,
        },
        controller_secret_ready,
    }
}

fn locked_core_version() -> Option<String> {
    serde_json::from_str::<serde_json::Value>(include_str!("../../binaries/manifest.json"))
        .ok()?
        .get("version")?
        .as_str()
        .map(str::to_owned)
}

#[cfg(windows)]
fn system_version() -> Option<String> {
    use std::mem::size_of;
    use windows_sys::{
        Wdk::System::SystemServices::RtlGetVersion,
        Win32::System::SystemInformation::OSVERSIONINFOW,
    };

    let mut info = OSVERSIONINFOW {
        dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32,
        ..Default::default()
    };
    // SAFETY: info points to writable OSVERSIONINFOW storage with the required size field set.
    let status = unsafe { RtlGetVersion(&mut info) };
    (status >= 0).then(|| {
        format_windows_version(info.dwMajorVersion, info.dwMinorVersion, info.dwBuildNumber)
    })
}

#[cfg(not(windows))]
fn system_version() -> Option<String> {
    None
}

fn format_windows_version(major: u32, minor: u32, build: u32) -> String {
    let name = if major == 10 && build >= 22_000 {
        "Windows 11"
    } else if major == 10 {
        "Windows 10"
    } else {
        "Windows"
    };
    format!("{name} {major}.{minor}.{build}")
}

#[cfg(test)]
mod tests {
    use super::{build_app_info, format_windows_version, locked_core_version};

    #[test]
    fn reports_the_current_application_stage() {
        let info = build_app_info(false, true);

        assert_eq!(info.name, "clashT");
        assert_eq!(info.stage, "stage_6");
        assert!(!info.core_installed);
        assert_eq!(info.core_version.as_deref(), Some("v1.19.30"));
        assert!(!info.system.architecture.is_empty());
        assert!(info.controller_secret_ready);
    }

    #[test]
    fn formats_current_windows_generations_from_the_native_build() {
        assert_eq!(
            format_windows_version(10, 0, 19_045),
            "Windows 10 10.0.19045"
        );
        assert_eq!(
            format_windows_version(10, 0, 26_100),
            "Windows 11 10.0.26100"
        );
        assert_eq!(format_windows_version(6, 3, 9_600), "Windows 6.3.9600");
    }

    #[test]
    fn reads_the_core_version_from_the_locked_asset_manifest() {
        assert_eq!(locked_core_version().as_deref(), Some("v1.19.30"));
    }
}
