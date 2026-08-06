use serde::{Deserialize, Serialize};

use crate::proxy::RuntimeMode;

pub(crate) const NETWORK_SETTINGS_VERSION: u16 = 2;

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum RoutingPolicy {
    #[default]
    Smart,
    FollowProfile,
    GlobalProxy,
    Direct,
}

impl RoutingPolicy {
    pub(crate) const fn mihomo_mode(self) -> RuntimeMode {
        match self {
            Self::Smart | Self::FollowProfile => RuntimeMode::Rule,
            Self::GlobalProxy => RuntimeMode::Global,
            Self::Direct => RuntimeMode::Direct,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct NetworkSettings {
    pub(crate) schema_version: u16,
    pub(crate) routing_policy: RoutingPolicy,
    pub(crate) allow_lan: bool,
    pub(crate) bypass: Vec<String>,
}

impl Default for NetworkSettings {
    fn default() -> Self {
        Self {
            schema_version: NETWORK_SETTINGS_VERSION,
            routing_policy: RoutingPolicy::Smart,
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
