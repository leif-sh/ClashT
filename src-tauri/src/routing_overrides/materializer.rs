use std::collections::{HashMap, HashSet};

use regex::Regex;
use serde_yaml_ng::{Mapping, Value};
use uuid::Uuid;

use crate::{
    error::AppError,
    routing_overrides::{
        normalize_ip_cidr, CustomGroupKind, GroupSelector, OutboundCatalogEntry,
        RoutingOverrideSet, RoutingValidationIssue, RoutingValidationSummary, RuleMatcher,
    },
};

const MAX_GROUP_DEPTH: usize = 8;
const MAX_EXPANDED_NODES: usize = 1024;

#[derive(Clone, Debug, Default)]
pub(crate) struct OutboundCatalog {
    nodes: Vec<SourceNode>,
    source_groups: HashSet<String>,
    custom_names: HashMap<Uuid, String>,
}

#[derive(Clone, Debug)]
struct SourceNode {
    name: String,
    proxy_type: String,
}

impl OutboundCatalog {
    pub(crate) fn from_root(root: &Mapping, set: &RoutingOverrideSet) -> Result<Self, AppError> {
        let nodes = sequence(root, "proxies")
            .iter()
            .filter_map(|value| {
                let mapping = value.as_mapping()?;
                Some(SourceNode {
                    name: string(mapping, "name")?,
                    proxy_type: string(mapping, "type").unwrap_or_else(|| "unknown".into()),
                })
            })
            .collect::<Vec<_>>();
        let source_groups = sequence(root, "proxy-groups")
            .iter()
            .filter_map(Value::as_mapping)
            .filter_map(|mapping| string(mapping, "name"))
            .collect::<HashSet<_>>();
        let custom_names = set
            .groups
            .iter()
            .filter(|group| group.enabled)
            .map(|group| (group.id, group.name.clone()))
            .collect();
        Ok(Self {
            nodes,
            source_groups,
            custom_names,
        })
    }

    pub(crate) fn entries(&self) -> Vec<OutboundCatalogEntry> {
        let mut entries = vec![
            OutboundCatalogEntry {
                id: "builtin:direct".into(),
                display_name: "DIRECT".into(),
                kind: "builtin",
                available: true,
            },
            OutboundCatalogEntry {
                id: "builtin:reject".into(),
                display_name: "REJECT".into(),
                kind: "builtin",
                available: true,
            },
        ];
        entries.extend(self.nodes.iter().map(|node| OutboundCatalogEntry {
            id: format!("source_node:{}", node.name),
            display_name: node.name.clone(),
            kind: "node",
            available: true,
        }));
        entries.extend(self.source_groups.iter().map(|name| OutboundCatalogEntry {
            id: format!("source_group:{name}"),
            display_name: name.clone(),
            kind: "source_group",
            available: true,
        }));
        entries.extend(
            self.custom_names
                .iter()
                .map(|(id, name)| OutboundCatalogEntry {
                    id: format!("custom_group:{id}"),
                    display_name: name.clone(),
                    kind: "custom_group",
                    available: true,
                }),
        );
        entries.sort_by(|left, right| left.id.cmp(&right.id));
        entries
    }

    pub(crate) fn validate(&self, set: &RoutingOverrideSet) -> RoutingValidationSummary {
        let mut issues = set.shape_issues();
        if !issues.is_empty() {
            issues.truncate(64);
            return summary(set, issues);
        }
        let reserved = ["global", "direct", "reject"];
        for (index, group) in set
            .groups
            .iter()
            .enumerate()
            .filter(|(_, group)| group.enabled)
        {
            let normalized = group.name.to_ascii_lowercase();
            if reserved.contains(&normalized.as_str())
                || self
                    .source_groups
                    .iter()
                    .any(|name| name.eq_ignore_ascii_case(&group.name))
            {
                issues.push(issue(
                    "routing_group_name_conflict",
                    &format!("groups.{index}.name"),
                ));
            }
            let mut visiting = HashSet::new();
            match self.expand_group(set, group.id, &mut visiting, 0) {
                Ok(nodes) if nodes.is_empty() => {
                    issues.push(issue("routing_group_empty", &format!("groups.{index}")))
                }
                Ok(_) => {}
                Err(AppError::RoutingGroupCycle) => {
                    issues.push(issue("routing_group_cycle", &format!("groups.{index}")))
                }
                Err(AppError::RoutingGroupEmpty) => {
                    issues.push(issue("routing_group_empty", &format!("groups.{index}")))
                }
                Err(_) => issues.push(issue(
                    "routing_outbound_missing",
                    &format!("groups.{index}"),
                )),
            }
        }
        for (index, rule) in set
            .rules
            .iter()
            .enumerate()
            .filter(|(_, rule)| rule.enabled)
        {
            if self.resolve_outbound(&rule.outbound).is_none() {
                issues.push(issue(
                    "routing_outbound_missing",
                    &format!("rules.{index}.outbound"),
                ));
            }
        }
        issues.truncate(64);
        summary(set, issues)
    }

    fn resolve_outbound(&self, id: &str) -> Option<String> {
        match id {
            "builtin:direct" => Some("DIRECT".into()),
            "builtin:reject" => Some("REJECT".into()),
            _ => id
                .strip_prefix("source_node:")
                .filter(|name| self.nodes.iter().any(|node| node.name == *name))
                .map(str::to_owned)
                .or_else(|| {
                    id.strip_prefix("source_group:")
                        .filter(|name| self.source_groups.contains(*name))
                        .map(str::to_owned)
                })
                .or_else(|| {
                    id.strip_prefix("custom_group:")
                        .and_then(|id| Uuid::parse_str(id).ok())
                        .and_then(|id| self.custom_names.get(&id).cloned())
                }),
        }
    }

    fn expand_group(
        &self,
        set: &RoutingOverrideSet,
        id: Uuid,
        visiting: &mut HashSet<Uuid>,
        depth: usize,
    ) -> Result<Vec<String>, AppError> {
        if depth >= MAX_GROUP_DEPTH || !visiting.insert(id) {
            return Err(AppError::RoutingGroupCycle);
        }
        let group = set
            .groups
            .iter()
            .find(|group| group.id == id && group.enabled)
            .ok_or(AppError::RoutingOutboundMissing)?;
        let mut members = Vec::new();
        for selector in &group.selectors {
            match selector {
                GroupSelector::Node(id) => {
                    let name = self
                        .resolve_outbound(id)
                        .ok_or(AppError::RoutingOutboundMissing)?;
                    if name == "DIRECT" || name == "REJECT" {
                        return Err(AppError::RoutingOutboundMissing);
                    }
                    members.push(name);
                }
                GroupSelector::ProxyType(proxy_type) => members.extend(
                    self.nodes
                        .iter()
                        .filter(|node| node.proxy_type.eq_ignore_ascii_case(proxy_type))
                        .map(|node| node.name.clone()),
                ),
                GroupSelector::Source(_) => {
                    members.extend(self.nodes.iter().map(|node| node.name.clone()))
                }
                GroupSelector::NameRegex(pattern) => {
                    let regex =
                        Regex::new(pattern).map_err(|_| AppError::RoutingOverridesInvalid)?;
                    members.extend(
                        self.nodes
                            .iter()
                            .filter(|node| regex.is_match(&node.name))
                            .map(|node| node.name.clone()),
                    );
                }
                GroupSelector::Group(child) => {
                    let child =
                        Uuid::parse_str(child).map_err(|_| AppError::RoutingOutboundMissing)?;
                    self.expand_group(set, child, visiting, depth + 1)?;
                    let name = self
                        .custom_names
                        .get(&child)
                        .ok_or(AppError::RoutingOutboundMissing)?;
                    members.push(name.clone());
                }
            }
            if members.len() > MAX_EXPANDED_NODES {
                return Err(AppError::RoutingOverridesInvalid);
            }
        }
        visiting.remove(&id);
        let mut seen = HashSet::new();
        members.retain(|member| seen.insert(member.clone()));
        if members.is_empty() {
            return Err(AppError::RoutingGroupEmpty);
        }
        Ok(members)
    }
}

pub(crate) fn materialize_overrides(
    root: &mut Mapping,
    set: &RoutingOverrideSet,
) -> Result<Vec<Value>, AppError> {
    let catalog = OutboundCatalog::from_root(root, set)?;
    let validation = catalog.validate(set);
    if !validation.valid {
        return Err(match validation.issues.first().map(|issue| issue.code) {
            Some("routing_group_cycle") => AppError::RoutingGroupCycle,
            Some("routing_group_empty") => AppError::RoutingGroupEmpty,
            Some("routing_outbound_missing") => AppError::RoutingOutboundMissing,
            _ => AppError::RoutingOverridesInvalid,
        });
    }
    let mut groups = sequence(root, "proxy-groups").to_vec();
    for group in set.groups.iter().filter(|group| group.enabled) {
        let mut mapping = Mapping::new();
        insert(&mut mapping, "name", Value::String(group.name.clone()));
        insert(
            &mut mapping,
            "type",
            Value::String(
                match group.kind {
                    CustomGroupKind::Select => "select",
                    CustomGroupKind::UrlTest => "url-test",
                    CustomGroupKind::Fallback => "fallback",
                    CustomGroupKind::LoadBalance => "load-balance",
                }
                .into(),
            ),
        );
        let members = catalog.expand_group(set, group.id, &mut HashSet::new(), 0)?;
        insert(
            &mut mapping,
            "proxies",
            Value::Sequence(members.into_iter().map(Value::String).collect()),
        );
        if group.kind != CustomGroupKind::Select {
            insert(
                &mut mapping,
                "url",
                Value::String("https://www.gstatic.com/generate_204".into()),
            );
            insert(&mut mapping, "interval", Value::Number(300.into()));
            insert(&mut mapping, "timeout", Value::Number(5000.into()));
        }
        groups.push(Value::Mapping(mapping));
    }
    if !groups.is_empty() {
        root.insert(
            Value::String("proxy-groups".into()),
            Value::Sequence(groups),
        );
    }
    set.rules
        .iter()
        .filter(|rule| rule.enabled)
        .map(|rule| {
            let outbound = catalog
                .resolve_outbound(&rule.outbound)
                .ok_or(AppError::RoutingOutboundMissing)?;
            Ok(Value::String(format_rule(&rule.matcher, &outbound)))
        })
        .collect()
}

fn format_rule(matcher: &RuleMatcher, outbound: &str) -> String {
    let value = matcher.value().trim();
    match matcher {
        RuleMatcher::Domain(_) => format!("DOMAIN,{value},{outbound}"),
        RuleMatcher::DomainSuffix(_) => {
            format!("DOMAIN-SUFFIX,{},{outbound}", value.trim_start_matches('.'))
        }
        RuleMatcher::IpCidr(_) => {
            let cidr = normalize_ip_cidr(value).unwrap_or_else(|| value.to_owned());
            if cidr.contains(':') {
                format!("IP-CIDR6,{cidr},{outbound},no-resolve")
            } else {
                format!("IP-CIDR,{cidr},{outbound},no-resolve")
            }
        }
        RuleMatcher::GeoSite(_) => format!("GEOSITE,{value},{outbound}"),
        RuleMatcher::GeoIp(_) => format!("GEOIP,{value},{outbound},no-resolve"),
        RuleMatcher::ProcessName(_) => format!("PROCESS-NAME,{value},{outbound}"),
        RuleMatcher::ProcessPath(_) => format!("PROCESS-PATH,{value},{outbound}"),
    }
}

fn sequence<'a>(mapping: &'a Mapping, key: &str) -> &'a [Value] {
    mapping
        .get(Value::String(key.into()))
        .and_then(Value::as_sequence)
        .map_or(&[], Vec::as_slice)
}

fn string(mapping: &Mapping, key: &str) -> Option<String> {
    mapping
        .get(Value::String(key.into()))
        .and_then(Value::as_str)
        .map(str::to_owned)
}

fn insert(mapping: &mut Mapping, key: &str, value: Value) {
    mapping.insert(Value::String(key.into()), value);
}

fn issue(code: &'static str, path: &str) -> RoutingValidationIssue {
    RoutingValidationIssue {
        code,
        path: path.to_owned(),
    }
}

fn summary(
    set: &RoutingOverrideSet,
    issues: Vec<RoutingValidationIssue>,
) -> RoutingValidationSummary {
    RoutingValidationSummary {
        valid: issues.is_empty(),
        issues,
        enabled_rule_count: set.rules.iter().filter(|rule| rule.enabled).count(),
        enabled_group_count: set.groups.iter().filter(|group| group.enabled).count(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::routing_overrides::{model::CustomProxyGroup, RuleOverride};

    #[test]
    fn materializes_custom_groups_and_all_rule_kinds_in_stable_order() {
        let group_id = Uuid::new_v4();
        let mut root: Value = serde_yaml_ng::from_str(
            "proxies:\n  - {name: Node A, type: ss}\nrules:\n  - MATCH,DIRECT\n",
        )
        .unwrap();
        let set = RoutingOverrideSet {
            schema_version: 1,
            revision: 0,
            groups: vec![CustomProxyGroup {
                id: group_id,
                name: "Custom".into(),
                enabled: true,
                kind: CustomGroupKind::UrlTest,
                selectors: vec![GroupSelector::Source("active".into())],
            }],
            rules: vec![RuleOverride {
                id: Uuid::new_v4(),
                name: "Domain".into(),
                enabled: true,
                matcher: RuleMatcher::Domain("example.com".into()),
                outbound: format!("custom_group:{group_id}"),
            }],
        };
        let rules = materialize_overrides(root.as_mapping_mut().unwrap(), &set).unwrap();
        assert_eq!(rules[0].as_str(), Some("DOMAIN,example.com,Custom"));
        let yaml = serde_yaml_ng::to_string(&root).unwrap();
        assert!(yaml.contains("type: url-test"));
        assert!(yaml.contains("generate_204"));
    }

    #[test]
    fn detects_group_cycles_and_missing_outbounds() {
        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        let set = RoutingOverrideSet {
            schema_version: 1,
            revision: 0,
            rules: Vec::new(),
            groups: vec![
                CustomProxyGroup {
                    id: a,
                    name: "A".into(),
                    enabled: true,
                    kind: CustomGroupKind::Select,
                    selectors: vec![GroupSelector::Group(b.to_string())],
                },
                CustomProxyGroup {
                    id: b,
                    name: "B".into(),
                    enabled: true,
                    kind: CustomGroupKind::Select,
                    selectors: vec![GroupSelector::Group(a.to_string())],
                },
            ],
        };
        let root = Mapping::new();
        let summary = OutboundCatalog::from_root(&root, &set)
            .unwrap()
            .validate(&set);
        assert!(!summary.valid);
        assert!(summary
            .issues
            .iter()
            .any(|issue| issue.code == "routing_group_cycle"));
    }
}
