use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CatalogSource {
    Controller,
    ValidatedConfig,
}

#[allow(dead_code)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ProxyGroupKind {
    Select,
    UrlTest,
    Fallback,
    LoadBalance,
    Global,
    Other,
}

#[allow(dead_code)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ProxyAvailability {
    Unknown,
    Available,
    Timeout,
    Failed,
}

#[allow(dead_code)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct ProxyNode {
    pub(crate) name: String,
    pub(crate) proxy_type: String,
    pub(crate) delay_ms: Option<u32>,
    pub(crate) availability: ProxyAvailability,
}

#[allow(dead_code)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct ProxyGroup {
    pub(crate) name: String,
    pub(crate) kind: ProxyGroupKind,
    pub(crate) current: Option<String>,
    pub(crate) selectable: bool,
    pub(crate) nodes: Vec<ProxyNode>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct ProxyCatalog {
    pub(crate) profile_id: String,
    pub(crate) source: CatalogSource,
    pub(crate) core_running: bool,
    pub(crate) groups: Vec<ProxyGroup>,
    pub(crate) fetched_at: String,
}

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum RuntimeMode {
    #[default]
    Rule,
    Global,
    Direct,
}

#[allow(dead_code)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct DelayResult {
    pub(crate) delay_ms: u32,
}
