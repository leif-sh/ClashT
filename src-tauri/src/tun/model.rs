use std::{
    collections::HashSet,
    net::{IpAddr, Ipv4Addr},
};

use ipnet::{IpNet, Ipv4Net};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::AppError;

const TUN_SETTINGS_SCHEMA_VERSION: u16 = 2;
pub(crate) const MAX_ROUTE_EXCLUDE_CIDRS: usize = 64;
pub(crate) const MAX_PROCESS_DIRECT_RULES: usize = 128;
const MAX_PROCESS_NAME_CHARS: usize = 260;
const MAX_PROCESS_PATH_CHARS: usize = 512;

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CaptureMode {
    #[default]
    SystemProxy,
    Tun,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ProcessMatcherKind {
    Name,
    Path,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ProcessDirectRule {
    pub(crate) id: Uuid,
    pub(crate) enabled: bool,
    pub(crate) kind: ProcessMatcherKind,
    pub(crate) value: String,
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
    #[serde(default)]
    pub(crate) exclusion_revision: u64,
    #[serde(default)]
    pub(crate) route_exclude_cidrs: Vec<String>,
    #[serde(default)]
    pub(crate) process_direct_rules: Vec<ProcessDirectRule>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct NormalizedExclusions {
    pub(crate) cidrs: Vec<String>,
    pub(crate) process_rules: Vec<ProcessDirectRule>,
    pub(crate) warnings: Vec<&'static str>,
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
            exclusion_revision: 0,
            route_exclude_cidrs: Vec::new(),
            process_direct_rules: Vec::new(),
        }
    }
}

impl TunSettings {
    pub(crate) fn migrate(mut self) -> Option<Self> {
        match self.schema_version {
            1 => {
                self.schema_version = TUN_SETTINGS_SCHEMA_VERSION;
                Some(self)
            }
            TUN_SETTINGS_SCHEMA_VERSION => Some(self),
            _ => None,
        }
    }

    pub(crate) fn validate(&self) -> bool {
        self.schema_version == TUN_SETTINGS_SCHEMA_VERSION
            && normalize_exclusions(&self.route_exclude_cidrs, &self.process_direct_rules).is_ok()
    }
}

pub(crate) fn normalize_exclusions(
    cidrs: &[String],
    process_rules: &[ProcessDirectRule],
) -> Result<NormalizedExclusions, AppError> {
    if cidrs.len() > MAX_ROUTE_EXCLUDE_CIDRS {
        return Err(AppError::TunExclusionInvalid);
    }
    let mut networks = Vec::<IpNet>::with_capacity(cidrs.len());
    for value in cidrs {
        let network = value
            .trim()
            .parse::<IpNet>()
            .map_err(|_| AppError::TunExclusionInvalid)?
            .trunc();
        validate_network(&network)?;
        if !networks.contains(&network) {
            networks.push(network);
        }
    }
    networks.sort_by_key(|network| {
        (
            network.addr().is_ipv6(),
            network.prefix_len(),
            network.addr(),
        )
    });
    let normalized_count = networks.len();
    let mut merged = Vec::<IpNet>::new();
    for network in networks {
        if merged.iter().any(|parent| parent.contains(&network.addr())) {
            continue;
        }
        merged.retain(|child| !network.contains(&child.addr()));
        merged.push(network);
    }
    merged.sort_by_key(|network| {
        (
            network.addr().is_ipv6(),
            network.addr(),
            network.prefix_len(),
        )
    });

    if process_rules.len() > MAX_PROCESS_DIRECT_RULES {
        return Err(AppError::TunProcessRuleInvalid);
    }
    let mut ids = HashSet::new();
    let mut identities = HashSet::new();
    let mut normalized_rules = Vec::with_capacity(process_rules.len());
    for rule in process_rules {
        if !ids.insert(rule.id) {
            return Err(AppError::TunProcessRuleInvalid);
        }
        let value = normalize_process_value(rule.kind, &rule.value)?;
        if !identities.insert((rule.kind, value.to_lowercase())) {
            return Err(AppError::TunProcessRuleInvalid);
        }
        normalized_rules.push(ProcessDirectRule {
            id: rule.id,
            enabled: rule.enabled,
            kind: rule.kind,
            value,
        });
    }

    Ok(NormalizedExclusions {
        cidrs: merged.iter().map(ToString::to_string).collect(),
        process_rules: normalized_rules,
        warnings: if merged.len() < normalized_count || normalized_count < cidrs.len() {
            vec!["redundant_cidrs_merged"]
        } else {
            Vec::new()
        },
    })
}

fn validate_network(network: &IpNet) -> Result<(), AppError> {
    if network.prefix_len() == 0 {
        return Err(AppError::TunExclusionReserved);
    }
    match network.addr() {
        IpAddr::V4(address) => {
            let reserved = IpNet::V4(
                Ipv4Net::new(Ipv4Addr::new(198, 18, 0, 0), 16)
                    .map_err(|_| AppError::TunExclusionReserved)?,
            );
            if (224..=239).contains(&address.octets()[0])
                || network.contains(&reserved.addr())
                || reserved.contains(&network.addr())
            {
                return Err(AppError::TunExclusionReserved);
            }
        }
        IpAddr::V6(address) if address.octets()[0] == 0xff => {
            return Err(AppError::TunExclusionReserved);
        }
        IpAddr::V6(_) => {}
    }
    Ok(())
}

pub(crate) fn normalize_process_value(
    kind: ProcessMatcherKind,
    value: &str,
) -> Result<String, AppError> {
    let value = value.trim();
    if value.is_empty()
        || value.chars().any(char::is_control)
        || value.contains(',')
        || value.contains('%')
    {
        return Err(AppError::TunProcessRuleInvalid);
    }
    match kind {
        ProcessMatcherKind::Name => {
            if value.chars().count() > MAX_PROCESS_NAME_CHARS
                || value.contains('/')
                || value.contains('\\')
                || matches!(value, "." | "..")
            {
                return Err(AppError::TunProcessRuleInvalid);
            }
            Ok(value.to_owned())
        }
        ProcessMatcherKind::Path => {
            if value.chars().count() > MAX_PROCESS_PATH_CHARS {
                return Err(AppError::TunProcessRuleInvalid);
            }
            let normalized = value.replace('/', "\\");
            let bytes = normalized.as_bytes();
            if bytes.len() < 4
                || !bytes[0].is_ascii_alphabetic()
                || bytes[1] != b':'
                || bytes[2] != b'\\'
                || normalized
                    .split('\\')
                    .any(|component| matches!(component, "." | ".."))
            {
                return Err(AppError::TunProcessRuleInvalid);
            }
            Ok(normalized)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(kind: ProcessMatcherKind, value: &str) -> ProcessDirectRule {
        ProcessDirectRule {
            id: Uuid::new_v4(),
            enabled: true,
            kind,
            value: value.into(),
        }
    }

    #[test]
    fn defaults_to_non_privileged_capture_and_migrates_v1() {
        let settings = TunSettings::default();
        assert_eq!(settings.capture_mode, CaptureMode::SystemProxy);
        assert!(settings.validate());
        let legacy: TunSettings = serde_json::from_str(
            r#"{"schema_version":1,"capture_mode":"system_proxy","strict_route":false}"#,
        )
        .unwrap();
        assert_eq!(legacy.migrate().unwrap().schema_version, 2);
    }

    #[test]
    fn normalizes_deduplicates_and_merges_contained_networks() {
        let normalized = normalize_exclusions(
            &[
                "192.168.1.8/24".into(),
                "192.168.0.0/16".into(),
                "fd00::1/8".into(),
            ],
            &[],
        )
        .unwrap();
        assert_eq!(normalized.cidrs, ["192.168.0.0/16", "fd00::/8"]);
        assert_eq!(normalized.warnings, ["redundant_cidrs_merged"]);
    }

    #[test]
    fn rejects_defaults_multicast_managed_fake_ip_and_limits() {
        for value in [
            "0.0.0.0/0",
            "::/0",
            "224.0.0.0/4",
            "ff00::/8",
            "198.18.1.0/24",
        ] {
            assert!(
                normalize_exclusions(&[value.into()], &[]).is_err(),
                "{value}"
            );
        }
        assert!(normalize_exclusions(&vec!["10.0.0.0/8".into(); 65], &[]).is_err());
    }

    #[test]
    fn validates_process_names_paths_and_duplicate_identities() {
        let valid = normalize_exclusions(
            &[],
            &[
                rule(ProcessMatcherKind::Name, "browser.exe"),
                rule(ProcessMatcherKind::Path, "C:/程序/客户端.exe"),
            ],
        )
        .unwrap();
        assert_eq!(valid.process_rules[1].value, "C:\\程序\\客户端.exe");
        for value in ["../bad.exe", "C:\\bad.exe", "%APPDATA%\\bad.exe"] {
            assert!(normalize_process_value(ProcessMatcherKind::Name, value).is_err());
        }
        assert!(normalize_process_value(ProcessMatcherKind::Path, "relative.exe").is_err());
    }

    #[test]
    fn rejects_unknown_fields_and_future_schema_versions() {
        assert!(serde_json::from_str::<TunSettings>(
            r#"{"schema_version":2,"capture_mode":"tun","strict_route":false,"device":"evil"}"#
        )
        .is_err());
        let settings = TunSettings {
            schema_version: 3,
            ..TunSettings::default()
        };
        assert!(!settings.validate());
    }
}
