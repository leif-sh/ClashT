use std::{
    collections::{HashMap, HashSet},
    path::{Component, Path, PathBuf},
};

use serde::Serialize;
use serde_yaml_ng::{Mapping, Value};

use crate::{
    error::AppError,
    profile::model::{CompositeDefinition, CompositeMember, ProfileId},
};

pub(crate) const MIN_COMPOSITE_MEMBERS: usize = 2;
pub(crate) const MAX_COMPOSITE_MEMBERS: usize = 32;

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub(crate) struct CompositePreview {
    pub node_count: usize,
    pub provider_count: usize,
    pub enabled_member_count: usize,
    pub warnings: Vec<CompositeWarning>,
    pub generated_names: Vec<String>,
    pub group_names: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub(crate) struct CompositeWarning {
    pub code: &'static str,
    pub member_id: String,
}

#[derive(Debug)]
pub(crate) struct CompositeBuild {
    pub source: Vec<u8>,
    pub preview: CompositePreview,
}

pub(crate) struct CompositeMemberSource<'a> {
    pub member: &'a CompositeMember,
    pub profile_dir: &'a Path,
    pub generated: &'a [u8],
}

pub(crate) fn validate_definition(
    definition: &CompositeDefinition,
    expected_id: ProfileId,
) -> Result<(), AppError> {
    if definition.schema_version != crate::profile::model::COMPOSITE_SCHEMA_VERSION
        || definition.profile_id != expected_id
        || !(MIN_COMPOSITE_MEMBERS..=MAX_COMPOSITE_MEMBERS).contains(&definition.members.len())
    {
        return Err(AppError::CompositeInvalid);
    }
    let mut ids = HashSet::new();
    let mut aliases = HashSet::new();
    let mut orders = HashSet::new();
    for member in &definition.members {
        let alias = member.alias.trim();
        if member.profile_id == expected_id
            || !ids.insert(member.profile_id)
            || !orders.insert(member.order)
            || alias.is_empty()
            || alias.chars().count() > 48
            || alias.chars().any(char::is_control)
            || alias.contains(']')
            || !aliases.insert(alias.to_lowercase())
        {
            return Err(AppError::CompositeInvalid);
        }
    }
    if !definition.members.iter().any(|member| member.enabled) {
        return Err(AppError::CompositeInvalid);
    }
    Ok(())
}

pub(crate) fn build_composite(
    definition: &CompositeDefinition,
    mut sources: Vec<CompositeMemberSource<'_>>,
) -> Result<CompositeBuild, AppError> {
    validate_definition(definition, definition.profile_id)?;
    sources.sort_by_key(|source| source.member.order);
    let mut proxies = Vec::new();
    let mut providers = Mapping::new();
    let mut provider_names = Vec::new();
    let mut generated_names = Vec::new();
    let mut warnings = Vec::new();

    for source in sources.into_iter().filter(|source| source.member.enabled) {
        let document: Value = serde_yaml_ng::from_slice(source.generated)
            .map_err(|_| AppError::CompositeGenerationFailed)?;
        let root = document
            .as_mapping()
            .ok_or(AppError::CompositeGenerationFailed)?;
        let mut duplicate_names = HashMap::<String, usize>::new();
        for proxy in sequence(root, "proxies") {
            let mut proxy = proxy
                .as_mapping()
                .cloned()
                .ok_or(AppError::CompositeGenerationFailed)?;
            let original = string(&proxy, "name").ok_or(AppError::CompositeGenerationFailed)?;
            let occurrence = duplicate_names.entry(original.clone()).or_default();
            *occurrence += 1;
            let suffix = if *occurrence == 1 {
                String::new()
            } else {
                warnings.push(CompositeWarning {
                    code: "composite_duplicate_node_name",
                    member_id: source.member.profile_id.to_string(),
                });
                format!(" #{}", *occurrence)
            };
            let name = format!("[{}] {}{}", source.member.alias.trim(), original, suffix);
            proxy.insert(Value::String("name".into()), Value::String(name.clone()));
            generated_names.push(name);
            proxies.push(Value::Mapping(proxy));
        }

        if let Some(member_providers) = root
            .get(Value::String("proxy-providers".into()))
            .and_then(Value::as_mapping)
        {
            let mut seen = HashSet::new();
            for (key, value) in member_providers {
                let original = key.as_str().ok_or(AppError::CompositeGenerationFailed)?;
                let base = format!(
                    "source_{}_{}",
                    id_prefix(source.member.profile_id),
                    sanitize_provider_name(original)
                );
                let mut name = base.clone();
                let mut suffix = 2usize;
                while providers.contains_key(Value::String(name.clone()))
                    || !seen.insert(name.clone())
                {
                    name = format!("{base}_{suffix}");
                    suffix += 1;
                }
                let mut provider = value
                    .as_mapping()
                    .cloned()
                    .ok_or(AppError::CompositeGenerationFailed)?;
                rewrite_provider_path(&mut provider, source.profile_dir)?;
                providers.insert(Value::String(name.clone()), Value::Mapping(provider));
                provider_names.push(name);
            }
        }
    }

    if proxies.is_empty() && providers.is_empty() {
        return Err(AppError::CompositeGenerationFailed);
    }

    let mut root = Mapping::new();
    if !proxies.is_empty() {
        root.insert(Value::String("proxies".into()), Value::Sequence(proxies));
    }
    if !providers.is_empty() {
        root.insert(
            Value::String("proxy-providers".into()),
            Value::Mapping(providers),
        );
    }
    let mut global = Mapping::new();
    insert(&mut global, "name", Value::String("GLOBAL".into()));
    insert(&mut global, "type", Value::String("select".into()));
    if !generated_names.is_empty() {
        insert(
            &mut global,
            "proxies",
            Value::Sequence(generated_names.iter().cloned().map(Value::String).collect()),
        );
    }
    if !provider_names.is_empty() {
        insert(
            &mut global,
            "use",
            Value::Sequence(provider_names.iter().cloned().map(Value::String).collect()),
        );
    }
    root.insert(
        Value::String("proxy-groups".into()),
        Value::Sequence(vec![Value::Mapping(global)]),
    );
    root.insert(
        Value::String("rules".into()),
        Value::Sequence(vec![Value::String("MATCH,GLOBAL".into())]),
    );
    let source = serde_yaml_ng::to_string(&Value::Mapping(root))
        .map_err(|_| AppError::CompositeGenerationFailed)?
        .into_bytes();
    Ok(CompositeBuild {
        source,
        preview: CompositePreview {
            node_count: generated_names.len(),
            provider_count: provider_names.len(),
            enabled_member_count: definition
                .members
                .iter()
                .filter(|member| member.enabled)
                .count(),
            warnings,
            generated_names,
            group_names: vec!["GLOBAL".into()],
        },
    })
}

fn rewrite_provider_path(provider: &mut Mapping, profile_dir: &Path) -> Result<(), AppError> {
    let key = Value::String("path".into());
    let Some(value) = provider.get_mut(&key) else {
        return Ok(());
    };
    let raw = value.as_str().ok_or(AppError::CompositeGenerationFailed)?;
    let path = PathBuf::from(raw);
    if path
        .components()
        .any(|component| component == Component::ParentDir)
    {
        return Err(AppError::CompositeGenerationFailed);
    }
    if path.is_relative() {
        *value = Value::String(profile_dir.join(path).to_string_lossy().into_owned());
    }
    Ok(())
}

fn id_prefix(id: ProfileId) -> String {
    id.to_string().chars().take(8).collect()
}

fn sanitize_provider_name(value: &str) -> String {
    let sanitized = value
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '_' {
                character.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect::<String>();
    let sanitized = sanitized.trim_matches('_');
    if sanitized.is_empty() {
        "provider".into()
    } else {
        sanitized.chars().take(48).collect()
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::model::{CompositeDefinition, CompositeMember, COMPOSITE_SCHEMA_VERSION};
    use tempfile::tempdir;

    fn definition(ids: [ProfileId; 2]) -> CompositeDefinition {
        CompositeDefinition {
            schema_version: COMPOSITE_SCHEMA_VERSION,
            profile_id: ProfileId::new(),
            revision: 1,
            members: ids
                .into_iter()
                .enumerate()
                .map(|(order, profile_id)| CompositeMember {
                    profile_id,
                    alias: format!("Source {}", order + 1),
                    enabled: true,
                    order: order as u16,
                })
                .collect(),
        }
    }

    #[test]
    fn rejects_duplicate_members_aliases_and_composite_self_reference() {
        let id = ProfileId::new();
        let mut value = definition([id, id]);
        assert!(validate_definition(&value, value.profile_id).is_err());
        value.members[1].profile_id = value.profile_id;
        assert!(validate_definition(&value, value.profile_id).is_err());
        value.members[1].profile_id = ProfileId::new();
        value.members[1].alias = value.members[0].alias.to_uppercase();
        assert!(validate_definition(&value, value.profile_id).is_err());
    }

    #[test]
    fn namespaces_nodes_and_providers_and_drops_member_routing_and_dns() {
        let ids = [ProfileId::new(), ProfileId::new()];
        let definition = definition(ids);
        let root = tempdir().unwrap();
        let first = br#"proxies:
  - {name: Shared, type: ss, server: 127.0.0.1, port: 443, cipher: aes-128-gcm, password: x}
  - {name: Shared, type: ss, server: 127.0.0.2, port: 443, cipher: aes-128-gcm, password: x}
proxy-providers:
  Remote: {type: http, url: 'https://example.com/sub', path: cache/provider.yaml}
rules: [MATCH,DIRECT]
dns: {enable: true, nameserver: [1.1.1.1]}
mixed-port: 1000
"#;
        let second = b"proxies:\n  - {name: Shared, type: direct}\n";
        let build = build_composite(
            &definition,
            vec![
                CompositeMemberSource {
                    member: &definition.members[0],
                    profile_dir: root.path(),
                    generated: first,
                },
                CompositeMemberSource {
                    member: &definition.members[1],
                    profile_dir: root.path(),
                    generated: second,
                },
            ],
        )
        .unwrap();
        let output = String::from_utf8(build.source).unwrap();
        assert!(output.contains("'[Source 1] Shared'"));
        assert!(output.contains("'[Source 1] Shared #2'"));
        assert!(output.contains("'[Source 2] Shared'"));
        assert!(output.contains("source_"));
        assert!(output.contains("GLOBAL"));
        assert!(!output.contains("nameserver"));
        assert!(!output.contains("mixed-port: 1000"));
        assert_eq!(build.preview.node_count, 3);
        assert_eq!(build.preview.provider_count, 1);
        assert_eq!(build.preview.warnings.len(), 1);
    }
}
