use serde::{Deserialize, Serialize};

use crate::proxy::RuntimeMode;

pub(crate) const NETWORK_SETTINGS_VERSION: u16 = 1;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub(crate) struct NetworkSettings {
    pub(crate) schema_version: u16,
    pub(crate) mode: RuntimeMode,
    pub(crate) allow_lan: bool,
    pub(crate) bypass: Vec<String>,
}

impl Default for NetworkSettings {
    fn default() -> Self {
        Self {
            schema_version: NETWORK_SETTINGS_VERSION,
            mode: RuntimeMode::Rule,
            allow_lan: false,
            bypass: vec!["localhost".into(), "127.*".into(), "<local>".into()],
        }
    }
}

impl NetworkSettings {
    pub(crate) fn validate(&self) -> bool {
        self.schema_version == NETWORK_SETTINGS_VERSION
            && self.bypass.len() <= 128
            && self.bypass.iter().all(|entry| {
                !entry.is_empty()
                    && entry.chars().count() <= 255
                    && !entry.contains(';')
                    && !entry.chars().any(char::is_control)
            })
            && self.bypass.iter().map(String::len).sum::<usize>() <= 4096
    }

    pub(crate) fn set_bypass(
        &mut self,
        entries: Vec<String>,
    ) -> Result<(), crate::error::AppError> {
        self.bypass = crate::system_proxy::normalize_bypass(entries)?;
        Ok(())
    }
}
