use serde::{Deserialize, Serialize};

const TUN_SETTINGS_SCHEMA_VERSION: u16 = 1;

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CaptureMode {
    #[default]
    SystemProxy,
    Tun,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TunSettings {
    pub(crate) schema_version: u16,
    pub(crate) capture_mode: CaptureMode,
    pub(crate) strict_route: bool,
    #[serde(default = "default_fallback_to_system_proxy")]
    pub(crate) fallback_to_system_proxy: bool,
    #[serde(default)]
    pub(crate) resume_local_core: bool,
    #[serde(default)]
    pub(crate) resume_system_proxy: bool,
}

const fn default_fallback_to_system_proxy() -> bool {
    true
}

impl Default for TunSettings {
    fn default() -> Self {
        Self {
            schema_version: TUN_SETTINGS_SCHEMA_VERSION,
            capture_mode: CaptureMode::SystemProxy,
            strict_route: false,
            fallback_to_system_proxy: true,
            resume_local_core: false,
            resume_system_proxy: false,
        }
    }
}

impl TunSettings {
    pub(crate) fn validate(&self) -> bool {
        self.schema_version == TUN_SETTINGS_SCHEMA_VERSION
    }
}

#[cfg(test)]
mod tests {
    use super::{CaptureMode, TunSettings};

    #[test]
    fn defaults_to_non_privileged_capture() {
        let settings = TunSettings::default();
        assert_eq!(settings.capture_mode, CaptureMode::SystemProxy);
        assert!(!settings.strict_route);
        assert!(settings.fallback_to_system_proxy);
        assert!(!settings.resume_local_core);
        assert!(!settings.resume_system_proxy);
        assert!(settings.validate());
    }

    #[test]
    fn rejects_unknown_fields_and_schema_versions() {
        assert!(serde_json::from_str::<TunSettings>(
            r#"{"schema_version":1,"capture_mode":"tun","strict_route":false,"device":"evil"}"#
        )
        .is_err());
        let settings = TunSettings {
            schema_version: 2,
            ..TunSettings::default()
        };
        assert!(!settings.validate());
    }

    #[test]
    fn older_settings_default_to_safe_non_resuming_snapshot_fields() {
        let settings: TunSettings = serde_json::from_str(
            r#"{"schema_version":1,"capture_mode":"system_proxy","strict_route":false}"#,
        )
        .unwrap();
        assert!(settings.fallback_to_system_proxy);
        assert!(!settings.resume_local_core);
        assert!(!settings.resume_system_proxy);
    }
}
