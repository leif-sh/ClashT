use serde::{Deserialize, Serialize};

pub const SETTINGS_VERSION: u16 = 1;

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
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            version: SETTINGS_VERSION,
            theme: ThemeMode::System,
            language: Language::ZhCn,
            start_core_on_launch: false,
            close_to_tray: true,
        }
    }
}

impl AppSettings {
    pub fn validate(&self) -> bool {
        self.version == SETTINGS_VERSION
    }
}
