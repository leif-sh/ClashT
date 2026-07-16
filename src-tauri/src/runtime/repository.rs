use std::{fs, path::PathBuf};

use crate::{
    error::AppError,
    profile::storage::{atomic_write, backup_corrupt_file},
    runtime::NetworkSettings,
};

#[derive(Debug)]
pub(crate) struct NetworkSettingsRepository {
    path: PathBuf,
    settings: NetworkSettings,
}

impl NetworkSettingsRepository {
    pub(crate) fn load(path: PathBuf) -> Result<Self, AppError> {
        let settings = match fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice::<NetworkSettings>(&bytes) {
                Ok(settings) if settings.validate() => settings,
                _ => {
                    backup_corrupt_file(&path)?;
                    return Err(AppError::InvalidNetworkSettings);
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                NetworkSettings::default()
            }
            Err(error) => return Err(error.into()),
        };
        let repository = Self { path, settings };
        repository.save(&repository.settings)?;
        Ok(repository)
    }

    pub(crate) fn get(&self) -> NetworkSettings {
        self.settings.clone()
    }

    #[allow(dead_code)]
    pub(crate) fn update(
        &mut self,
        settings: NetworkSettings,
    ) -> Result<NetworkSettings, AppError> {
        if !settings.validate() {
            return Err(AppError::InvalidNetworkSettings);
        }
        self.save(&settings)?;
        self.settings = settings;
        Ok(self.get())
    }

    fn save(&self, settings: &NetworkSettings) -> Result<(), AppError> {
        let bytes =
            serde_json::to_vec_pretty(settings).map_err(|_| AppError::InvalidNetworkSettings)?;
        atomic_write(&self.path, &bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::NetworkSettingsRepository;
    use crate::{error::AppError, proxy::RuntimeMode};
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn persists_defaults_and_updates() {
        let root = tempdir().unwrap();
        let path = root.path().join("network-settings.json");
        let mut repository = NetworkSettingsRepository::load(path.clone()).unwrap();
        let mut settings = repository.get();
        settings.mode = RuntimeMode::Global;
        settings.allow_lan = true;
        repository.update(settings.clone()).unwrap();

        assert_eq!(
            NetworkSettingsRepository::load(path).unwrap().get(),
            settings
        );
    }

    #[test]
    fn corrupt_or_unsupported_settings_fail_closed() {
        let root = tempdir().unwrap();
        let path = root.path().join("network-settings.json");
        fs::write(&path, r#"{"schema_version":99}"#).unwrap();

        assert!(matches!(
            NetworkSettingsRepository::load(path.clone()),
            Err(AppError::InvalidNetworkSettings)
        ));
        assert!(path.with_extension("json.corrupt").is_file());
    }
}
