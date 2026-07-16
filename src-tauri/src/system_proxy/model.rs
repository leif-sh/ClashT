use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::error::AppError;

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct WindowsProxySnapshot {
    pub(crate) proxy_enable: bool,
    pub(crate) proxy_server: Option<String>,
    pub(crate) proxy_override: Option<String>,
    pub(crate) auto_config_url: Option<String>,
    pub(crate) auto_detect: Option<bool>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SystemProxyState {
    Disabled,
    Unmanaged,
    Managed,
    OwnershipLost,
    RecoveryRequired,
    GuardCorrupt,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub(crate) struct SystemProxyStatus {
    pub(crate) state: SystemProxyState,
    pub(crate) enabled: bool,
}

pub(crate) fn normalize_bypass(entries: Vec<String>) -> Result<Vec<String>, AppError> {
    let mut normalized = Vec::new();
    let mut seen = HashSet::new();
    for entry in entries {
        let entry = entry.trim();
        if entry.is_empty() {
            continue;
        }
        if entry.chars().count() > 255 || entry.contains(';') || entry.chars().any(char::is_control)
        {
            return Err(AppError::InvalidProxyBypass);
        }
        let key = entry.to_lowercase();
        if seen.insert(key) {
            normalized.push(entry.to_owned());
        }
    }
    if normalized.len() > 128 || normalized.iter().map(String::len).sum::<usize>() > 4096 {
        return Err(AppError::InvalidProxyBypass);
    }
    Ok(normalized)
}

#[cfg(test)]
mod tests {
    use super::normalize_bypass;

    #[test]
    fn normalizes_empty_and_duplicate_bypass_entries() {
        assert_eq!(
            normalize_bypass(vec![" localhost ".into(), "".into(), "LOCALHOST".into()]).unwrap(),
            vec!["localhost"]
        );
    }

    #[test]
    fn rejects_unsafe_bypass_entries() {
        assert!(normalize_bypass(vec!["local;evil".into()]).is_err());
        assert!(normalize_bypass(vec!["line\nbreak".into()]).is_err());
    }

    #[test]
    fn accepts_unicode_and_rejects_bypass_size_limits_before_windows_writes() {
        assert_eq!(
            normalize_bypass(vec!["本地.example".into(), "<local>".into()]).unwrap(),
            vec!["本地.example", "<local>"]
        );
        assert!(normalize_bypass(vec!["x".repeat(256)]).is_err());
        assert!(normalize_bypass(
            (0..129)
                .map(|index| format!("host-{index}.local"))
                .collect()
        )
        .is_err());
        assert!(normalize_bypass(
            (0..128)
                .map(|index| format!("{index:03}-{}", "x".repeat(30)))
                .collect()
        )
        .is_err());
    }
}
