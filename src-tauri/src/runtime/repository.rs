use std::{fs, path::PathBuf};

use crate::{
    error::AppError,
    profile::storage::{atomic_write, recover_interrupted_write},
    proxy::RuntimeMode,
    runtime::{NetworkSettings, RoutingPolicy},
};

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct NetworkSettingsV1 {
    schema_version: u16,
    mode: RuntimeMode,
    allow_lan: bool,
    bypass: Vec<String>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct NetworkSettingsV2 {
    schema_version: u16,
    routing_policy: RoutingPolicy,
    allow_lan: bool,
    bypass: Vec<String>,
}

#[derive(serde::Deserialize)]
struct VersionProbe {
    schema_version: u16,
}

#[derive(Debug)]
pub(crate) struct NetworkSettingsRepository {
    path: PathBuf,
    settings: NetworkSettings,
}

impl NetworkSettingsRepository {
    pub(crate) fn load(path: PathBuf) -> Result<Self, AppError> {
        recover_interrupted_write(&path)?;
        let settings = match fs::read(&path) {
            Ok(bytes) => parse_settings(&bytes)?,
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

fn parse_settings(bytes: &[u8]) -> Result<NetworkSettings, AppError> {
    let version: VersionProbe =
        serde_json::from_slice(bytes).map_err(|_| AppError::InvalidNetworkSettings)?;
    let settings = match version.schema_version {
        1 => {
            let previous: NetworkSettingsV1 =
                serde_json::from_slice(bytes).map_err(|_| AppError::InvalidNetworkSettings)?;
            if previous.schema_version != 1 {
                return Err(AppError::InvalidNetworkSettings);
            }
            NetworkSettings {
                schema_version: super::model::NETWORK_SETTINGS_VERSION,
                routing_policy: match previous.mode {
                    RuntimeMode::Rule => RoutingPolicy::FollowProfile,
                    RuntimeMode::Global => RoutingPolicy::GlobalProxy,
                    RuntimeMode::Direct => RoutingPolicy::Direct,
                },
                allow_lan: previous.allow_lan,
                bypass: previous.bypass,
                dns: Default::default(),
            }
        }
        2 => {
            let previous: NetworkSettingsV2 =
                serde_json::from_slice(bytes).map_err(|_| AppError::InvalidNetworkSettings)?;
            if previous.schema_version != 2 {
                return Err(AppError::InvalidNetworkSettings);
            }
            NetworkSettings {
                schema_version: super::model::NETWORK_SETTINGS_VERSION,
                routing_policy: previous.routing_policy,
                allow_lan: previous.allow_lan,
                bypass: previous.bypass,
                dns: Default::default(),
            }
        }
        super::model::NETWORK_SETTINGS_VERSION => {
            serde_json::from_slice(bytes).map_err(|_| AppError::InvalidNetworkSettings)?
        }
        _ => return Err(AppError::InvalidNetworkSettings),
    };
    settings
        .validate()
        .then_some(settings)
        .ok_or(AppError::InvalidNetworkSettings)
}

#[cfg(test)]
mod tests {
    use super::NetworkSettingsRepository;
    use crate::{error::AppError, runtime::RoutingPolicy};
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn persists_defaults_and_updates() {
        let root = tempdir().unwrap();
        let path = root.path().join("network-settings.json");
        let mut repository = NetworkSettingsRepository::load(path.clone()).unwrap();
        let mut settings = repository.get();
        settings.routing_policy = RoutingPolicy::GlobalProxy;
        settings.allow_lan = true;
        repository.update(settings.clone()).unwrap();

        assert_eq!(
            NetworkSettingsRepository::load(path).unwrap().get(),
            settings
        );
    }

    #[test]
    fn corrupt_or_unsupported_settings_fail_closed_without_moving_the_source() {
        let root = tempdir().unwrap();
        let path = root.path().join("network-settings.json");
        fs::write(&path, r#"{"schema_version":99}"#).unwrap();

        assert!(matches!(
            NetworkSettingsRepository::load(path.clone()),
            Err(AppError::InvalidNetworkSettings)
        ));
        assert_eq!(
            fs::read_to_string(path).unwrap(),
            r#"{"schema_version":99}"#
        );
    }

    #[test]
    fn migrates_each_v1_mode_without_changing_traffic_intent() {
        for (mode, expected) in [
            ("rule", RoutingPolicy::FollowProfile),
            ("global", RoutingPolicy::GlobalProxy),
            ("direct", RoutingPolicy::Direct),
        ] {
            let root = tempdir().unwrap();
            let path = root.path().join("network-settings.json");
            fs::write(
                &path,
                format!(
                    r#"{{"schema_version":1,"mode":"{mode}","allow_lan":true,"bypass":["localhost"]}}"#
                ),
            )
            .unwrap();

            let settings = NetworkSettingsRepository::load(path.clone()).unwrap().get();
            assert_eq!(settings.routing_policy, expected);
            let persisted = fs::read_to_string(path).unwrap();
            assert!(persisted.contains("\"schema_version\": 3"));
            assert!(persisted.contains("\"routing_policy\""));
            assert!(!persisted.contains("\"mode\""));
        }
    }

    #[test]
    fn a_new_install_defaults_to_smart() {
        let root = tempdir().unwrap();
        let settings = NetworkSettingsRepository::load(root.path().join("network-settings.json"))
            .unwrap()
            .get();
        assert_eq!(settings.routing_policy, RoutingPolicy::Smart);
    }

    #[test]
    fn migrates_v2_with_equivalent_profile_dns_behavior() {
        let root = tempdir().unwrap();
        let path = root.path().join("network-settings.json");
        fs::write(
            &path,
            r#"{"schema_version":2,"routing_policy":"follow_profile","allow_lan":false,"bypass":["localhost"]}"#,
        )
        .unwrap();

        let settings = NetworkSettingsRepository::load(path.clone()).unwrap().get();
        assert_eq!(settings.routing_policy, RoutingPolicy::FollowProfile);
        assert_eq!(
            settings.dns.source,
            crate::runtime::DnsSource::FollowProfile
        );
        assert!(fs::read_to_string(path)
            .unwrap()
            .contains("\"schema_version\": 3"));
    }
}
