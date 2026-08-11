use std::{
    fs,
    path::{Path, PathBuf},
};

use tauri::{AppHandle, Manager};

use crate::error::AppError;

#[derive(Clone, Debug)]
pub struct AppPaths {
    pub root: PathBuf,
    pub config: PathBuf,
    pub data: PathBuf,
    pub logs: PathBuf,
    pub cache: PathBuf,
    pub runtime: PathBuf,
}

impl AppPaths {
    pub fn discover(app: &AppHandle) -> Result<Self, AppError> {
        let root = app
            .path()
            .app_data_dir()
            .map_err(|error| AppError::PathUnavailable(error.to_string()))?;
        Self::from_root(root)
    }

    pub fn from_root(root: PathBuf) -> Result<Self, AppError> {
        let paths = Self {
            config: root.join("config"),
            data: root.join("data"),
            logs: root.join("logs"),
            cache: root.join("cache"),
            runtime: root.join("runtime"),
            root,
        };
        paths.create_all()?;
        Ok(paths)
    }

    pub fn settings_file(&self) -> PathBuf {
        self.config.join("settings.json")
    }

    pub fn controller_secret_file(&self) -> PathBuf {
        self.data.join("controller.secret")
    }

    pub fn profiles_dir(&self) -> PathBuf {
        self.data.join("profiles")
    }

    pub fn runtime_control_dir(&self) -> PathBuf {
        self.data.join("runtime-control")
    }

    pub fn network_settings_file(&self) -> PathBuf {
        self.runtime_control_dir().join("network-settings.json")
    }

    pub fn tun_settings_file(&self) -> PathBuf {
        self.runtime_control_dir().join("tun-settings.json")
    }

    pub fn proxy_selections_file(&self) -> PathBuf {
        self.runtime_control_dir().join("selections.json")
    }

    pub fn proxy_guard_file(&self) -> PathBuf {
        self.runtime_control_dir().join("proxy-guard.json")
    }

    pub fn recovery_history_file(&self) -> PathBuf {
        self.logs.join("recovery-history.json")
    }

    pub fn proxy_chains_file(&self) -> PathBuf {
        self.runtime_control_dir().join("proxy-chains.json")
    }

    pub fn routing_assets_dir(&self) -> PathBuf {
        self.data.join("routing")
    }

    pub fn routing_update_state_file(&self) -> PathBuf {
        self.runtime_control_dir().join("routing-update-state.json")
    }

    pub fn routing_overrides_file(&self) -> PathBuf {
        self.runtime_control_dir().join("routing-overrides.json")
    }

    pub fn webdav_settings_file(&self) -> PathBuf {
        self.config.join("webdav.json")
    }

    pub fn backup_work_dir(&self) -> PathBuf {
        self.cache.join("backup")
    }

    pub fn client_log_file(&self) -> PathBuf {
        self.logs.join("client.log")
    }

    #[allow(dead_code)]
    pub fn profile_index_file(&self) -> PathBuf {
        self.profiles_dir().join("index.json")
    }

    pub fn active_config_file(&self) -> PathBuf {
        self.runtime.join("active.yaml")
    }

    #[allow(dead_code)]
    pub fn previous_active_config_file(&self) -> PathBuf {
        self.runtime.join("previous-active.yaml")
    }

    fn create_all(&self) -> Result<(), AppError> {
        for path in [
            &self.root,
            &self.config,
            &self.data,
            &self.logs,
            &self.cache,
            &self.runtime,
            &self.profiles_dir(),
            &self.runtime_control_dir(),
        ] {
            create_directory(path)?;
        }
        Ok(())
    }
}

fn create_directory(path: &Path) -> Result<(), AppError> {
    fs::create_dir_all(path)?;
    let metadata = fs::metadata(path)?;
    if !metadata.is_dir() {
        return Err(AppError::PathUnavailable(path.display().to_string()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::AppPaths;
    use std::{
        fs,
        time::{SystemTime, UNIX_EPOCH},
    };

    #[test]
    fn creates_the_application_directory_layout() {
        let root = std::env::temp_dir().join(format!(
            "clasht-paths-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let paths = AppPaths::from_root(root.clone()).unwrap();

        assert!(paths.config.is_dir());
        assert!(paths.data.is_dir());
        assert!(paths.logs.is_dir());
        assert!(paths.cache.is_dir());
        assert!(paths.runtime.is_dir());
        assert!(paths.profiles_dir().is_dir());
        assert!(paths.runtime_control_dir().is_dir());
        assert_eq!(
            paths.network_settings_file(),
            paths
                .data
                .join("runtime-control")
                .join("network-settings.json")
        );
        assert_eq!(
            paths.tun_settings_file(),
            paths.data.join("runtime-control").join("tun-settings.json")
        );
        assert_eq!(
            paths.proxy_selections_file(),
            paths.data.join("runtime-control").join("selections.json")
        );
        assert_eq!(
            paths.proxy_guard_file(),
            paths.data.join("runtime-control").join("proxy-guard.json")
        );
        assert_eq!(
            paths.routing_overrides_file(),
            paths
                .data
                .join("runtime-control")
                .join("routing-overrides.json")
        );
        assert_eq!(
            paths.proxy_chains_file(),
            paths.data.join("runtime-control").join("proxy-chains.json")
        );
        assert_eq!(
            paths.profile_index_file(),
            paths.data.join("profiles").join("index.json")
        );
        assert_eq!(
            paths.active_config_file(),
            paths.runtime.join("active.yaml")
        );
        assert_eq!(
            paths.previous_active_config_file(),
            paths.runtime.join("previous-active.yaml")
        );
        fs::remove_dir_all(root).unwrap();
    }
}
