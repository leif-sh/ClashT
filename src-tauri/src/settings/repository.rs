use std::{
    fs,
    path::{Path, PathBuf},
};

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
    #[cfg(test)]
    pub fn load(path: PathBuf) -> Result<Self, AppError> {
        Self::load_inner(path, &[])
    }

    // Persist settings before removing legacy values. A v2 settings file is the
    // commit marker, so interrupted cleanup never resurrects a deleted UA.
    pub(crate) fn load_with_profiles(path: PathBuf, profiles: &Path) -> Result<Self, AppError> {
        let index_path = profiles.join("index.json");
        crate::profile::storage::recover_interrupted_write(&index_path)?;
        let mut index: Option<serde_json::Value> = match fs::read(&index_path) {
            Ok(bytes) => {
                Some(serde_json::from_slice(&bytes).map_err(|_| AppError::ProfileIndexCorrupt)?)
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(error.into()),
        };
        let mut legacy = Vec::new();
        let mut changed = false;
        if let Some(index) = index.as_mut() {
            let records = index
                .get_mut("profiles")
                .and_then(serde_json::Value::as_array_mut)
                .ok_or(AppError::ProfileIndexCorrupt)?;
            for record in records {
                if let Some(value) = record
                    .as_object_mut()
                    .and_then(|record| record.remove("subscription_user_agent"))
                {
                    changed = true;
                    if let Some(value) = value
                        .as_str()
                        .filter(|value| crate::profile::validate_user_agent(value).is_ok())
                    {
                        legacy.push(value.to_owned());
                    }
                }
            }
        }
        let repository = Self::load_inner(path, &legacy)?;
        if changed {
            let bytes =
                serde_json::to_vec_pretty(&index).map_err(|_| AppError::ProfileStorageInvalid)?;
            atomic_write(&index_path, &bytes)?;
        }
        Ok(repository)
    }

    fn load_inner(path: PathBuf, legacy: &[String]) -> Result<Self, AppError> {
        crate::profile::storage::recover_interrupted_write(&path)?;
        let defaults = || {
            let mut settings = AppSettings::default();
            for value in legacy {
                if !settings.subscription_user_agents.contains(value) {
                    settings.subscription_user_agents.push(value.clone());
                }
            }
            settings
        };
        let settings = match fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice::<AppSettings>(&bytes) {
                Ok(mut settings) if settings.version == 1 => {
                    settings.version = super::model::SETTINGS_VERSION;
                    settings.subscription_user_agents = defaults().subscription_user_agents;
                    settings
                }
                Ok(settings) if settings.validate() => settings,
                _ => {
                    backup_corrupt_file(&path)?;
                    defaults()
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => defaults(),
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
        let bytes = serde_json::to_vec_pretty(&settings).map_err(|_| AppError::InvalidSettings)?;
        atomic_write(&self.path, &bytes)?;
        self.settings = settings;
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

    #[test]
    fn migrates_old_values_once_and_recovers_interrupted_cleanup() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("settings.json");
        let profiles = root.path().join("profiles");
        fs::create_dir(&profiles).unwrap();
        fs::write(&path, r#"{"version":1,"theme":"dark"}"#).unwrap();
        let old_index = serde_json::json!({"schema_version":2,"profiles":[
            {"subscription_user_agent":"mihomo"},
            {"subscription_user_agent":"custom/1"},
            {"subscription_user_agent":"custom/1"},
            {"subscription_user_agent":"bad\r\nvalue"},
            {"subscription_user_agent":"ClashMeta"}
        ]});
        let index_path = profiles.join("index.json");
        fs::write(&index_path, serde_json::to_vec(&old_index).unwrap()).unwrap();
        let mut repository =
            SettingsRepository::load_with_profiles(path.clone(), &profiles).unwrap();
        let mut expected = AppSettings::default().subscription_user_agents;
        expected.extend(["mihomo".to_owned(), "custom/1".to_owned()]);
        assert_eq!(repository.get().version, 2);
        assert_eq!(repository.get().theme, ThemeMode::Dark);
        assert_eq!(repository.get().subscription_user_agents, expected);
        assert!(!fs::read_to_string(&index_path)
            .unwrap()
            .contains("subscription_user_agent"));

        // Simulate the old index surviving after settings were committed.
        fs::write(&index_path, serde_json::to_vec(&old_index).unwrap()).unwrap();
        let mut settings = repository.get();
        settings.subscription_user_agents = vec!["chosen".to_owned()];
        repository.update(settings).unwrap();
        let reloaded = SettingsRepository::load_with_profiles(path, &profiles).unwrap();
        assert_eq!(reloaded.get().subscription_user_agents, ["chosen"]);
        assert!(!fs::read_to_string(&index_path)
            .unwrap()
            .contains("subscription_user_agent"));
    }

    #[test]
    fn failed_settings_write_preserves_memory_and_legacy_profile_values() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("settings.json");
        let mut repository = SettingsRepository::load(path.clone()).unwrap();
        let previous = repository.get();
        let mut next = previous.clone();
        next.subscription_user_agents.reverse();
        let blocked = root.path().join("blocked");
        fs::write(&blocked, b"not a directory").unwrap();
        repository.path = blocked.join("settings.json");
        assert!(repository.update(next).is_err());
        assert_eq!(repository.get(), previous);
        let profiles = root.path().join("profiles");
        fs::create_dir(&profiles).unwrap();
        let index = r#"{"profiles":[{"subscription_user_agent":"custom"}]}"#;
        fs::write(profiles.join("index.json"), index).unwrap();
        assert!(
            SettingsRepository::load_with_profiles(repository.path.clone(), &profiles).is_err()
        );
        assert_eq!(
            fs::read_to_string(profiles.join("index.json")).unwrap(),
            index
        );
    }

    #[test]
    fn validates_ordered_user_agents() {
        let defaults = AppSettings::default();
        assert_eq!(
            defaults.subscription_user_agents,
            [
                "mihomo/1.19.28",
                "clash-verge",
                "FLClash",
                "mihomo.party/v2.0.0 (clash.meta)",
                "ClashMeta"
            ]
        );
        for invalid in [
            vec![],
            vec!["same", "same"],
            vec![""],
            vec![" bad"],
            vec!["bad\nheader"],
        ] {
            let mut settings = defaults.clone();
            settings.subscription_user_agents = invalid.into_iter().map(str::to_owned).collect();
            assert!(!settings.validate());
        }
        let mut settings = defaults;
        settings.subscription_user_agents = vec!["a".repeat(257)];
        assert!(!settings.validate());
        settings.subscription_user_agents = vec!["a".repeat(256)];
        assert!(settings.validate());
    }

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
