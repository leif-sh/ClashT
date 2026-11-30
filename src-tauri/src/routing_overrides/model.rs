use std::{collections::HashSet, net::IpAddr, path::Component};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::AppError;

pub(crate) const ROUTING_OVERRIDE_SCHEMA_VERSION: u16 = 1;
pub(crate) const MAX_RULES: usize = 512;
pub(crate) const MAX_GROUPS: usize = 64;
pub(crate) const MAX_SELECTORS: usize = 32;
const MAX_NAME_CHARS: usize = 128;
const MAX_VALUE_CHARS: usize = 512;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RoutingOverrideSet {
    pub schema_version: u16,
    pub revision: u64,
    pub rules: Vec<RuleOverride>,
    pub groups: Vec<CustomProxyGroup>,
}

impl Default for RoutingOverrideSet {
    fn default() -> Self {
        Self {
            schema_version: ROUTING_OVERRIDE_SCHEMA_VERSION,
            revision: 0,
            rules: Vec::new(),
            groups: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RuleOverride {
    pub id: Uuid,
    pub name: String,
    pub enabled: bool,
    pub matcher: RuleMatcher,
    pub outbound: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "value")]
pub(crate) enum RuleMatcher {
    Domain(String),
    DomainSuffix(String),
    IpCidr(String),
    GeoSite(String),
    GeoIp(String),
    ProcessName(String),
    ProcessPath(String),
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CustomGroupKind {
    Select,
    UrlTest,
    Fallback,
    LoadBalance,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CustomProxyGroup {
    pub id: Uuid,
    pub name: String,
    pub enabled: bool,
    pub kind: CustomGroupKind,
    pub selectors: Vec<GroupSelector>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "value")]
pub(crate) enum GroupSelector {
    Node(String),
    ProxyType(String),
    Source(String),
    NameRegex(String),
    Group(String),
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub(crate) struct RoutingValidationIssue {
    pub code: &'static str,
    pub path: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub(crate) struct RoutingValidationSummary {
    pub valid: bool,
    pub issues: Vec<RoutingValidationIssue>,
    pub enabled_rule_count: usize,
    pub enabled_group_count: usize,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub(crate) struct OutboundCatalogEntry {
    pub id: String,
    pub display_name: String,
    pub kind: &'static str,
    pub available: bool,
}

impl RoutingOverrideSet {
    pub(crate) fn validate_shape(&self) -> Result<(), AppError> {
        if self.shape_issues().is_empty() {
            Ok(())
        } else {
            Err(AppError::RoutingOverridesInvalid)
        }
    }

    pub(crate) fn shape_issues(&self) -> Vec<RoutingValidationIssue> {
        let mut issues = Vec::new();
        if self.schema_version != ROUTING_OVERRIDE_SCHEMA_VERSION
            || self.rules.len() > MAX_RULES
            || self.groups.len() > MAX_GROUPS
        {
            issues.push(RoutingValidationIssue {
                code: "routing_overrides_invalid",
                path: "set".into(),
            });
            return issues;
        }
        let mut ids = HashSet::new();
        for (index, rule) in self.rules.iter().enumerate() {
            if !ids.insert(rule.id) {
                issues.push(RoutingValidationIssue {
                    code: "routing_overrides_invalid",
                    path: format!("rules.{index}.id"),
                });
            }
            if !valid_name(&rule.name) {
                issues.push(RoutingValidationIssue {
                    code: "routing_overrides_invalid",
                    path: format!("rules.{index}.name"),
                });
            }
            if !rule.matcher.is_valid() {
                issues.push(RoutingValidationIssue {
                    code: "routing_overrides_invalid",
                    path: format!("rules.{index}.matcher.value"),
                });
            }
            if !valid_outbound_id(&rule.outbound) {
                issues.push(RoutingValidationIssue {
                    code: "routing_overrides_invalid",
                    path: format!("rules.{index}.outbound"),
                });
            }
        }
        let mut names = HashSet::new();
        for (index, group) in self.groups.iter().enumerate() {
            let normalized = group.name.to_ascii_lowercase();
            if !ids.insert(group.id) {
                issues.push(RoutingValidationIssue {
                    code: "routing_overrides_invalid",
                    path: format!("groups.{index}.id"),
                });
            }
            if !valid_name(&group.name) || !names.insert(normalized) {
                issues.push(RoutingValidationIssue {
                    code: "routing_overrides_invalid",
                    path: format!("groups.{index}.name"),
                });
            }
            if group.selectors.is_empty() || group.selectors.len() > MAX_SELECTORS {
                issues.push(RoutingValidationIssue {
                    code: "routing_overrides_invalid",
                    path: format!("groups.{index}.selectors"),
                });
                continue;
            }
            for (selector_index, selector) in group.selectors.iter().enumerate() {
                if !selector.is_valid() {
                    issues.push(RoutingValidationIssue {
                        code: "routing_overrides_invalid",
                        path: format!("groups.{index}.selectors.{selector_index}"),
                    });
                }
            }
        }
        issues
    }

    pub(crate) fn uses_geo_rules(&self) -> bool {
        self.rules.iter().any(|rule| {
            rule.enabled
                && matches!(
                    rule.matcher,
                    RuleMatcher::GeoSite(_) | RuleMatcher::GeoIp(_)
                )
        })
    }
}

pub(crate) fn validate_rule_shape(rule: &RuleOverride) -> bool {
    valid_name(&rule.name) && valid_outbound_id(&rule.outbound) && rule.matcher.is_valid()
}

impl RuleMatcher {
    pub(crate) fn value(&self) -> &str {
        match self {
            Self::Domain(value)
            | Self::DomainSuffix(value)
            | Self::IpCidr(value)
            | Self::GeoSite(value)
            | Self::GeoIp(value)
            | Self::ProcessName(value)
            | Self::ProcessPath(value) => value,
        }
    }

    fn is_valid(&self) -> bool {
        let value = self.value().trim();
        if value.is_empty() || value.chars().count() > MAX_VALUE_CHARS || has_control(value) {
            return false;
        }
        match self {
            Self::Domain(_) | Self::DomainSuffix(_) => valid_domain(value),
            Self::IpCidr(_) => valid_cidr(value),
            Self::GeoSite(_) | Self::GeoIp(_) => valid_token(value),
            Self::ProcessName(_) => !value.contains(['/', '\\', '*', '?', ',']),
            Self::ProcessPath(_) => {
                !value.contains(['*', '?', ','])
                    && !std::path::Path::new(value)
                        .components()
                        .any(|component| component == Component::ParentDir)
            }
        }
    }
}

impl GroupSelector {
    fn is_valid(&self) -> bool {
        match self {
            Self::Node(value) => valid_outbound_id(value),
            Self::ProxyType(value) => valid_token(value),
            Self::Source(value) => value == "active",
            Self::NameRegex(value) => {
                !value.is_empty() && value.chars().count() <= MAX_NAME_CHARS && !has_control(value)
            }
            Self::Group(value) => Uuid::parse_str(value.trim()).is_ok(),
        }
    }
}

fn valid_name(value: &str) -> bool {
    let value = value.trim();
    !value.is_empty()
        && value.chars().count() <= MAX_NAME_CHARS
        && !has_control(value)
        && !value.contains(',')
}

fn valid_outbound_id(value: &str) -> bool {
    matches!(value, "builtin:direct" | "builtin:reject")
        || value.strip_prefix("source_node:").is_some_and(valid_name)
        || value.strip_prefix("source_group:").is_some_and(valid_name)
        || value
            .strip_prefix("custom_group:")
            .is_some_and(|value| Uuid::parse_str(value).is_ok())
}

fn valid_domain(value: &str) -> bool {
    let value = value.trim_start_matches('.');
    value.len() <= 253
        && value.contains('.')
        && value.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .chars()
                    .all(|character| character.is_ascii_alphanumeric() || character == '-')
        })
}

pub(crate) fn normalize_ip_cidr(value: &str) -> Option<String> {
    let value = value.trim();
    if let Some((address, prefix)) = value.split_once('/') {
        let address = address.parse::<IpAddr>().ok()?;
        let prefix = prefix.parse::<u8>().ok()?;
        let max_prefix = if address.is_ipv4() { 32 } else { 128 };
        return (prefix <= max_prefix).then(|| format!("{address}/{prefix}"));
    }
    match value.parse::<IpAddr>().ok()? {
        IpAddr::V4(address) => Some(format!("{address}/32")),
        IpAddr::V6(address) => Some(format!("{address}/128")),
    }
}

fn valid_cidr(value: &str) -> bool {
    normalize_ip_cidr(value).is_some()
}

fn valid_token(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= MAX_NAME_CHARS
        && value
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_'))
}

fn has_control(value: &str) -> bool {
    value.chars().any(char::is_control)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(matcher: RuleMatcher) -> RuleOverride {
        RuleOverride {
            id: Uuid::new_v4(),
            name: "Rule".into(),
            enabled: true,
            matcher,
            outbound: "builtin:direct".into(),
        }
    }

    #[test]
    fn validates_every_supported_matcher() {
        for matcher in [
            RuleMatcher::Domain("example.com".into()),
            RuleMatcher::DomainSuffix("example.com".into()),
            RuleMatcher::IpCidr("2001:db8::/32".into()),
            RuleMatcher::IpCidr("1.1.1.1".into()),
            RuleMatcher::IpCidr("2001:db8::1".into()),
            RuleMatcher::GeoSite("cn".into()),
            RuleMatcher::GeoIp("cn".into()),
            RuleMatcher::ProcessName("browser.exe".into()),
            RuleMatcher::ProcessPath(r"C:\\Apps\\browser.exe".into()),
        ] {
            let mut set = RoutingOverrideSet::default();
            set.rules.push(rule(matcher));
            assert!(set.validate_shape().is_ok());
        }
        assert_eq!(normalize_ip_cidr("1.1.1.1").as_deref(), Some("1.1.1.1/32"));
        assert_eq!(
            normalize_ip_cidr("2001:db8::1").as_deref(),
            Some("2001:db8::1/128")
        );
    }

    #[test]
    fn deserializes_empty_group_selector_and_reports_granular_shape_issues() {
        let parsed: RoutingOverrideSet = serde_json::from_value(serde_json::json!({
            "schema_version": 1,
            "revision": 0,
            "rules": [],
            "groups": [{
                "id": Uuid::new_v4(),
                "name": "Custom",
                "enabled": true,
                "kind": "select",
                "selectors": [{ "kind": "group", "value": "" }]
            }]
        }))
        .unwrap();
        let issues = parsed.shape_issues();
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].code, "routing_overrides_invalid");
        assert_eq!(issues[0].path, "groups.0.selectors.0");
    }

    #[test]
    fn rejects_path_traversal_invalid_cidr_and_duplicate_ids() {
        let id = Uuid::new_v4();
        let set = RoutingOverrideSet {
            rules: vec![
                RuleOverride {
                    id,
                    name: "one".into(),
                    enabled: true,
                    matcher: RuleMatcher::IpCidr("10.0.0.0/99".into()),
                    outbound: "builtin:direct".into(),
                },
                RuleOverride {
                    id,
                    name: "two".into(),
                    enabled: true,
                    matcher: RuleMatcher::ProcessPath(r"C:\\Apps\\..\\secret".into()),
                    outbound: "builtin:direct".into(),
                },
            ],
            ..RoutingOverrideSet::default()
        };
        assert!(set.validate_shape().is_err());
    }
}
