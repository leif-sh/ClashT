use std::{fs, path::PathBuf};

use crate::{
    error::AppError,
    profile::storage::{atomic_write, backup_corrupt_file},
    settings::AppSettings,
};

#[derive(Debug)]
pub struct SettingsRepository {
    path: PathBuf,
    settings: AppSettings,
}

impl SettingsRepository {
    pub fn load(path: PathBuf) -> Result<Self, AppError> {
        let settings = match fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice::<AppSettings>(&bytes) {
                Ok(settings) if settings.validate() => settings,
                _ => {
                    backup_corrupt_file(&path)?;
                    AppSettings::default()
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => AppSettings::default(),
            Err(error) => return Err(error.into()),
        };

        let mut repository = Self { path, settings };
        repository.save_current()?;
        Ok(repository)
    }

    pub fn get(&self) -> AppSettings {
        self.settings.clone()
    }

    pub fn update(&mut self, settings: AppSettings) -> Result<AppSettings, AppError> {
        if !settings.validate() {
            return Err(AppError::InvalidSettings);
        }
        self.settings = settings;
        self.save_current()?;
        Ok(self.get())
    }

    fn save_current(&mut self) -> Result<(), AppError> {
        let bytes =
            serde_json::to_vec_pretty(&self.settings).map_err(|_| AppError::InvalidSettings)?;
        atomic_write(&self.path, &bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::SettingsRepository;
    use crate::settings::{
        model::{Language, ThemeMode},
        AppSettings,
    };
    use std::{
        fs,
        time::{SystemTime, UNIX_EPOCH},
    };

    fn test_path(name: &str) -> std::path::PathBuf {
        std::env::temp_dir()
            .join(format!(
                "clasht-settings-{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ))
            .join(name)
    }

    #[test]
    fn creates_and_persists_default_settings() {
        let path = test_path("settings.json");
        let mut repository = SettingsRepository::load(path.clone()).unwrap();
        let mut settings = repository.get();
        settings.theme = ThemeMode::Dark;
        settings.language = Language::En;
        repository.update(settings.clone()).unwrap();

        assert_eq!(
            SettingsRepository::load(path.clone()).unwrap().get(),
            settings
        );
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn backs_up_corrupt_settings_and_recovers_defaults() {
        let path = test_path("settings.json");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, b"{broken").unwrap();

        let repository = SettingsRepository::load(path.clone()).unwrap();

        assert_eq!(repository.get(), AppSettings::default());
        assert!(path.with_extension("json.corrupt").is_file());
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}
