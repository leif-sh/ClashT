use serde::{Deserialize, Serialize};

pub const SETTINGS_VERSION: u16 = 2;

pub const DEFAULT_SUBSCRIPTION_USER_AGENTS: [&str; 5] = [
    "mihomo/1.19.28",
    "clash-verge",
    "FLClash",
    "mihomo.party/v2.0.0 (clash.meta)",
    "ClashMeta",
];

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub enum Language {
    #[default]
    #[serde(rename = "zh-CN")]
    ZhCn,
    #[serde(rename = "en")]
    En,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub struct AppSettings {
    pub version: u16,
    pub theme: ThemeMode,
    pub language: Language,
    pub start_core_on_launch: bool,
    pub close_to_tray: bool,
    pub subscription_user_agents: Vec<String>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            version: SETTINGS_VERSION,
            theme: ThemeMode::System,
            language: Language::ZhCn,
            start_core_on_launch: false,
            close_to_tray: true,
            subscription_user_agents: DEFAULT_SUBSCRIPTION_USER_AGENTS.map(str::to_owned).to_vec(),
        }
    }
}

impl AppSettings {
    pub fn validate(&self) -> bool {
        self.version == SETTINGS_VERSION
            && !self.subscription_user_agents.is_empty()
            && self
                .subscription_user_agents
                .iter()
                .enumerate()
                .all(|(index, value)| {
                    crate::profile::validate_user_agent(value).is_ok()
                        && !self.subscription_user_agents[..index].contains(value)
                })
    }
}
