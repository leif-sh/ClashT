use std::{collections::HashMap, fs, path::Path};

use serde_yaml_ng::Value;

use crate::{
    error::AppError,
    proxy::{ProxyAvailability, ProxyGroup, ProxyGroupKind, ProxyNode},
};

pub(crate) struct OfflineCatalog;

impl OfflineCatalog {
    pub(crate) fn load(
        path: &Path,
        selections: &HashMap<String, String>,
    ) -> Result<Vec<ProxyGroup>, AppError> {
        let document: Value = serde_yaml_ng::from_slice(&fs::read(path)?)
            .map_err(|_| AppError::InvalidRuntimeConfig)?;
        let root = document
            .as_mapping()
            .ok_or(AppError::InvalidRuntimeConfig)?;
        let proxies = sequence(root, "proxies");
        let mut nodes = HashMap::new();
        for proxy in proxies {
            let Some(mapping) = proxy.as_mapping() else {
                continue;
            };
            let Some(name) = string(mapping, "name") else {
                continue;
            };
            let proxy_type = string(mapping, "type").unwrap_or_else(|| "Unknown".into());
            nodes.insert(
                name.clone(),
                ProxyNode {
                    name,
                    proxy_type,
                    delay_ms: None,
                    availability: ProxyAvailability::Unknown,
                },
            );
        }

        let group_values = sequence(root, "proxy-groups");
        let group_types = group_values
            .iter()
            .filter_map(|group| {
                let mapping = group.as_mapping()?;
                Some((
                    string(mapping, "name")?,
                    string(mapping, "type").unwrap_or_else(|| "Unknown".into()),
                ))
            })
            .collect::<HashMap<_, _>>();
        let mut groups = Vec::new();
        for group in group_values {
            let Some(mapping) = group.as_mapping() else {
                continue;
            };
            let Some(name) = string(mapping, "name") else {
                continue;
            };
            let kind = group_kind(&string(mapping, "type").unwrap_or_default());
            let group_nodes = string_sequence(mapping, "proxies")
                .into_iter()
                .filter_map(|name| {
                    nodes.get(&name).cloned().or_else(|| {
                        group_types.get(&name).map(|proxy_type| ProxyNode {
                            name,
                            proxy_type: proxy_type.clone(),
                            delay_ms: None,
                            availability: ProxyAvailability::Unknown,
                        })
                    })
                })
                .collect::<Vec<_>>();
            let current = selections
                .get(&name)
                .filter(|selected| group_nodes.iter().any(|node| &node.name == *selected))
                .cloned();
            groups.push(ProxyGroup {
                name,
                selectable: kind == ProxyGroupKind::Select,
                kind,
                current,
                nodes: group_nodes,
            });
        }

        if !nodes.is_empty() {
            let mut global_nodes = nodes.into_values().collect::<Vec<_>>();
            global_nodes.extend(group_types.into_iter().map(|(name, proxy_type)| ProxyNode {
                name,
                proxy_type,
                delay_ms: None,
                availability: ProxyAvailability::Unknown,
            }));
            global_nodes.sort_by(|left, right| left.name.cmp(&right.name));
            let current = selections
                .get("GLOBAL")
                .filter(|selected| global_nodes.iter().any(|node| &node.name == *selected))
                .cloned();
            groups.push(ProxyGroup {
                name: "GLOBAL".into(),
                kind: ProxyGroupKind::Global,
                current,
                selectable: true,
                nodes: global_nodes,
            });
        }
        groups.sort_by(|left, right| left.name.cmp(&right.name));
        Ok(groups)
    }
}

fn sequence<'a>(mapping: &'a serde_yaml_ng::Mapping, key: &str) -> &'a [Value] {
    mapping
        .get(Value::String(key.into()))
        .and_then(Value::as_sequence)
        .map_or(&[], Vec::as_slice)
}

fn string(mapping: &serde_yaml_ng::Mapping, key: &str) -> Option<String> {
    mapping
        .get(Value::String(key.into()))
        .and_then(Value::as_str)
        .map(str::to_owned)
}

fn string_sequence(mapping: &serde_yaml_ng::Mapping, key: &str) -> Vec<String> {
    mapping
        .get(Value::String(key.into()))
        .and_then(Value::as_sequence)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

fn group_kind(value: &str) -> ProxyGroupKind {
    match value.to_ascii_lowercase().as_str() {
        "select" | "selector" => ProxyGroupKind::Select,
        "url-test" | "urltest" => ProxyGroupKind::UrlTest,
        "fallback" => ProxyGroupKind::Fallback,
        "load-balance" | "loadbalance" => ProxyGroupKind::LoadBalance,
        _ => ProxyGroupKind::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::OfflineCatalog;
    use crate::proxy::{ProxyAvailability, ProxyGroupKind};
    use std::{collections::HashMap, fs};
    use tempfile::tempdir;

    #[test]
    fn extracts_only_public_fields_and_overlays_valid_selections() {
        let root = tempdir().unwrap();
        let path = root.path().join("generated.yaml");
        fs::write(&path, "proxies:\n  - {name: Node A, type: ss, server: private.example, password: private}\n  - {name: Node B, type: trojan, server: private.example, uuid: private}\nproxy-groups:\n  - {name: Select, type: select, proxies: [Node A, Node B]}\n  - {name: Auto, type: url-test, proxies: [Node A]}\nrules:\n  - MATCH,Select\n").unwrap();
        let selections = HashMap::from([("Select".into(), "Node B".into())]);

        let groups = OfflineCatalog::load(&path, &selections).unwrap();
        let select = groups.iter().find(|group| group.name == "Select").unwrap();
        assert_eq!(select.kind, ProxyGroupKind::Select);
        assert_eq!(select.current.as_deref(), Some("Node B"));
        assert_eq!(select.nodes[0].availability, ProxyAvailability::Unknown);
        assert!(groups
            .iter()
            .any(|group| group.kind == ProxyGroupKind::Global));
        let public = serde_json::to_string(&groups).unwrap();
        assert!(!public.contains("private.example"));
        assert!(!public.contains("password"));
        assert!(!public.contains("uuid"));
    }

    #[test]
    fn preserves_group_references_without_private_configuration() {
        let root = tempdir().unwrap();
        let path = root.path().join("generated.yaml");
        fs::write(&path, "proxies:\n  - {name: Node, type: ss, server: private}\nproxy-groups:\n  - {name: Auto, type: url-test, proxies: [Node]}\n  - {name: Select, type: select, proxies: [Auto, Node]}\nrules:\n  - MATCH,Select\n").unwrap();

        let groups = OfflineCatalog::load(&path, &HashMap::new()).unwrap();
        let select = groups.iter().find(|group| group.name == "Select").unwrap();
        assert_eq!(select.nodes[0].name, "Auto");
        assert_eq!(select.nodes[0].proxy_type, "url-test");
    }

    #[test]
    fn valid_direct_only_profile_returns_an_empty_catalog() {
        let root = tempdir().unwrap();
        let path = root.path().join("generated.yaml");
        fs::write(&path, "rules:\n  - MATCH,DIRECT\n").unwrap();

        assert!(OfflineCatalog::load(&path, &HashMap::new())
            .unwrap()
            .is_empty());
    }
}
