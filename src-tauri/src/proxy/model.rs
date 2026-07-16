use serde::{Deserialize, Serialize};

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
