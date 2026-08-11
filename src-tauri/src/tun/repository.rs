use std::{fs, path::PathBuf};

use crate::{
    error::AppError,
    profile::storage::{atomic_write, backup_corrupt_file, recover_interrupted_write},
    tun::TunSettings,
};

pub(crate) struct TunSettingsRepository {
    path: PathBuf,
    settings: TunSettings,
}

impl TunSettingsRepository {
    pub(crate) fn load(path: PathBuf) -> Result<Self, AppError> {
        recover_interrupted_write(&path)?;
        let settings = match fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice::<TunSettings>(&bytes)
                .ok()
                .and_then(TunSettings::migrate)
            {
                Some(settings) if settings.validate() => settings,
                _ => {
                    backup_corrupt_file(&path)?;
                    TunSettings::default()
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => TunSettings::default(),
            Err(error) => return Err(error.into()),
        };
        let repository = Self { path, settings };
        repository.save()?;
        Ok(repository)
    }

    pub(crate) fn get(&self) -> TunSettings {
        self.settings.clone()
    }

    pub(crate) fn update(&mut self, settings: TunSettings) -> Result<TunSettings, AppError> {
        if !settings.validate() {
            return Err(AppError::InvalidTunSettings);
        }
        self.settings = settings;
        self.save()?;
        Ok(self.get())
    }

    fn save(&self) -> Result<(), AppError> {
        let bytes =
            serde_json::to_vec_pretty(&self.settings).map_err(|_| AppError::InvalidTunSettings)?;
        atomic_write(&self.path, &bytes)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::TunSettingsRepository;
    use crate::tun::{CaptureMode, TunSettings};
    use tempfile::tempdir;

    #[test]
    fn persists_valid_settings_and_defaults_to_system_proxy() {
        let root = tempdir().unwrap();
        let path = root.path().join("tun.json");
        let mut repository = TunSettingsRepository::load(path.clone()).unwrap();
        assert_eq!(repository.get(), TunSettings::default());

        repository
            .update(TunSettings {
                capture_mode: CaptureMode::Tun,
                strict_route: true,
                ..TunSettings::default()
            })
            .unwrap();
        assert_eq!(
            TunSettingsRepository::load(path)
                .unwrap()
                .get()
                .capture_mode,
            CaptureMode::Tun
        );
    }

    #[test]
    fn backs_up_invalid_settings_and_recovers_safe_defaults() {
        let root = tempdir().unwrap();
        let path = root.path().join("tun.json");
        fs::write(&path, r#"{"schema_version":99}"#).unwrap();

        let repository = TunSettingsRepository::load(path.clone()).unwrap();
        assert_eq!(repository.get(), TunSettings::default());
        assert!(root.path().join("tun.json.corrupt").exists());
    }
}
