use std::{collections::HashSet, fs, path::PathBuf};

use serde::{Deserialize, Serialize};
use serde_yaml_ng::{Mapping, Value};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::{
    error::AppError,
    profile::{
        storage::{atomic_write, backup_corrupt_file, recover_interrupted_write},
        ProfileId,
    },
};

pub(crate) const CHAIN_SCHEMA_VERSION: u16 = 1;
const STORE_SCHEMA_VERSION: u16 = 1;
const MAX_CHAINS: usize = 16;
const MAX_NAME_CHARS: usize = 96;
pub(crate) const MANAGED_CHAIN_PREFIX: &str = "__clasht_chain_";

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ProxyReferenceKind {
    Node,
    SelectGroup,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ProxyReference {
    pub profile_id: ProfileId,
    pub source_id: String,
    pub stable_id: String,
    pub name: String,
    pub kind: ProxyReferenceKind,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ChainDefinition {
    pub schema_version: u16,
    pub revision: u64,
    pub id: Uuid,
    pub name: String,
    pub enabled: bool,
    pub profile_id: ProfileId,
    pub dialer: ProxyReference,
    pub exit: ProxyReference,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ChainStore {
    schema_version: u16,
    revision: u64,
    definitions: Vec<ChainDefinition>,
}

impl Default for ChainStore {
    fn default() -> Self {
        Self {
            schema_version: STORE_SCHEMA_VERSION,
            revision: 0,
            definitions: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub(crate) struct ChainCandidate {
    pub stable_id: String,
    pub source_id: String,
    pub name: String,
    pub proxy_type: String,
    pub kind: ProxyReferenceKind,
    pub dialer_supported: bool,
    pub exit_supported: bool,
    pub unsupported_reason: Option<&'static str>,
}

#[derive(Debug)]
pub(crate) struct ChainRepository {
    path: PathBuf,
    store: ChainStore,
}

impl ChainRepository {
    pub(crate) fn load(path: PathBuf) -> Result<Self, AppError> {
        recover_interrupted_write(&path)?;
        let store = match fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice::<ChainStore>(&bytes) {
                Ok(store) if validate_store(&store).is_ok() => store,
                _ => {
                    backup_corrupt_file(&path)?;
                    return Err(AppError::ChainInvalid);
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => ChainStore::default(),
            Err(error) => return Err(error.into()),
        };
        let repository = Self { path, store };
        if !repository.path.exists() {
            repository.save(&repository.store)?;
        }
        Ok(repository)
    }

    pub(crate) fn revision(&self) -> u64 {
        self.store.revision
    }

    pub(crate) fn definitions(&self) -> Vec<ChainDefinition> {
        self.store.definitions.clone()
    }

    pub(crate) fn for_profile(&self, profile_id: ProfileId) -> Vec<ChainDefinition> {
        self.store
            .definitions
            .iter()
            .filter(|definition| definition.profile_id == profile_id)
            .cloned()
            .collect()
    }

    pub(crate) fn update(
        &mut self,
        expected_revision: u64,
        definition: ChainDefinition,
    ) -> Result<Vec<ChainDefinition>, AppError> {
        if expected_revision != self.store.revision {
            return Err(AppError::ChainConflict);
        }
        validate_definition(&definition)?;
        let mut next = self.store.clone();
        if definition.enabled
            && next.definitions.iter().any(|existing| {
                existing.profile_id == definition.profile_id
                    && existing.enabled
                    && existing.id != definition.id
            })
        {
            return Err(AppError::ChainInvalid);
        }
        if let Some(existing) = next
            .definitions
            .iter_mut()
            .find(|existing| existing.id == definition.id)
        {
            *existing = definition;
        } else {
            if next.definitions.len() >= MAX_CHAINS {
                return Err(AppError::ChainInvalid);
            }
            next.definitions.push(definition);
        }
        next.revision = next
            .revision
            .checked_add(1)
            .ok_or(AppError::ChainConflict)?;
        validate_store(&next)?;
        self.save(&next)?;
        self.store = next;
        Ok(self.definitions())
    }

    pub(crate) fn disable(
        &mut self,
        expected_revision: u64,
        id: Uuid,
    ) -> Result<Vec<ChainDefinition>, AppError> {
        let mut definition = self
            .store
            .definitions
            .iter()
            .find(|definition| definition.id == id)
            .cloned()
            .ok_or(AppError::ChainInvalid)?;
        definition.enabled = false;
        definition.revision = definition.revision.saturating_add(1);
        self.update(expected_revision, definition)
    }

    pub(crate) fn remove_profile(&mut self, profile_id: ProfileId) -> Result<(), AppError> {
        if !self
            .store
            .definitions
            .iter()
            .any(|definition| definition.profile_id == profile_id)
        {
            return Ok(());
        }
        let mut next = self.store.clone();
        next.definitions
            .retain(|definition| definition.profile_id != profile_id);
        next.revision = next
            .revision
            .checked_add(1)
            .ok_or(AppError::ChainConflict)?;
        self.save(&next)?;
        self.store = next;
        Ok(())
    }

    fn save(&self, store: &ChainStore) -> Result<(), AppError> {
        let bytes = serde_json::to_vec_pretty(store).map_err(|_| AppError::ChainInvalid)?;
        atomic_write(&self.path, &bytes)
    }
}

pub(crate) fn chain_candidates(
    profile_id: ProfileId,
    path: &std::path::Path,
) -> Result<Vec<ChainCandidate>, AppError> {
    let document: Value =
        serde_yaml_ng::from_slice(&fs::read(path)?).map_err(|_| AppError::InvalidRuntimeConfig)?;
    let root = document
        .as_mapping()
        .ok_or(AppError::InvalidRuntimeConfig)?;
    let mut candidates = candidates_from_mapping(profile_id, root)?;
    candidates.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(candidates)
}

pub(crate) fn materialize_chain(
    root: &mut Mapping,
    profile_id: ProfileId,
    definitions: &[ChainDefinition],
) -> Result<Option<String>, AppError> {
    let enabled = definitions
        .iter()
        .filter(|definition| definition.profile_id == profile_id && definition.enabled)
        .collect::<Vec<_>>();
    if enabled.len() > 1 {
        return Err(AppError::ChainInvalid);
    }
    let Some(definition) = enabled.first() else {
        return Ok(None);
    };
    validate_definition(definition)?;
    let candidates = candidates_from_root(profile_id, root)?;
    let dialer = candidates
        .iter()
        .find(|candidate| candidate.stable_id == definition.dialer.stable_id)
        .filter(|candidate| candidate.dialer_supported)
        .ok_or(AppError::ChainProxyMissing)?;
    let exit = candidates
        .iter()
        .find(|candidate| candidate.stable_id == definition.exit.stable_id)
        .filter(|candidate| candidate.exit_supported)
        .ok_or(AppError::ChainProxyMissing)?;
    if dialer.stable_id == exit.stable_id || definition.dialer.name == definition.exit.name {
        return Err(AppError::ChainCycle);
    }
    let proxies = root
        .get_mut(Value::String("proxies".into()))
        .and_then(Value::as_sequence_mut)
        .ok_or(AppError::ChainProxyUnsupported)?;
    let exit_mapping = proxies
        .iter()
        .filter_map(Value::as_mapping)
        .find(|mapping| string(mapping, "name").as_deref() == Some(exit.name.as_str()))
        .cloned()
        .ok_or(AppError::ChainProxyMissing)?;
    let derived_name = format!("{MANAGED_CHAIN_PREFIX}{}_exit", definition.id.simple());
    let group_name = format!("{MANAGED_CHAIN_PREFIX}{}", definition.id.simple());
    if candidates
        .iter()
        .any(|candidate| candidate.name == derived_name || candidate.name == group_name)
    {
        return Err(AppError::ChainInvalid);
    }
    let mut derived = exit_mapping;
    derived.insert(
        Value::String("name".into()),
        Value::String(derived_name.clone()),
    );
    derived.insert(
        Value::String("dialer-proxy".into()),
        Value::String(dialer.name.clone()),
    );
    proxies.push(Value::Mapping(derived));
    let groups = root
        .entry(Value::String("proxy-groups".into()))
        .or_insert_with(|| Value::Sequence(Vec::new()))
        .as_sequence_mut()
        .ok_or(AppError::InvalidRuntimeConfig)?;
    let mut group = Mapping::new();
    group.insert(
        Value::String("name".into()),
        Value::String(group_name.clone()),
    );
    group.insert(Value::String("type".into()), Value::String("select".into()));
    group.insert(
        Value::String("proxies".into()),
        Value::Sequence(vec![Value::String(derived_name)]),
    );
    groups.push(Value::Mapping(group));
    Ok(Some(group_name))
}

pub(crate) fn stable_proxy_id(profile_id: ProfileId, source_id: &str, name: &str) -> String {
    let digest = Sha256::digest(format!("{profile_id}\0{source_id}\0{name}").as_bytes());
    digest[..16]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn candidates_from_root(
    profile_id: ProfileId,
    root: &Mapping,
) -> Result<Vec<ChainCandidate>, AppError> {
    candidates_from_mapping(profile_id, root)
}

fn candidates_from_mapping(
    profile_id: ProfileId,
    root: &Mapping,
) -> Result<Vec<ChainCandidate>, AppError> {
    let mut candidates = Vec::new();
    let eligible_names = sequence(root, "proxies")
        .iter()
        .filter_map(Value::as_mapping)
        .filter_map(|mapping| {
            let name = string(mapping, "name")?;
            (!name.starts_with(MANAGED_CHAIN_PREFIX)
                && !mapping.contains_key(Value::String("dialer-proxy".into()))
                && !reserved_proxy_name(&name))
            .then_some(name)
        })
        .collect::<HashSet<_>>();
    for value in sequence(root, "proxies") {
        let Some(mapping) = value.as_mapping() else {
            continue;
        };
        let Some(name) = string(mapping, "name") else {
            continue;
        };
        let source_id = source_id(&name);
        let has_dialer = mapping.contains_key(Value::String("dialer-proxy".into()));
        let managed = name.starts_with(MANAGED_CHAIN_PREFIX) || reserved_proxy_name(&name);
        candidates.push(ChainCandidate {
            stable_id: stable_proxy_id(profile_id, &source_id, &name),
            source_id,
            name,
            proxy_type: string(mapping, "type").unwrap_or_default(),
            kind: ProxyReferenceKind::Node,
            dialer_supported: !has_dialer && !managed,
            exit_supported: !has_dialer && !managed,
            unsupported_reason: (has_dialer || managed).then_some("existing_chain"),
        });
    }
    for value in sequence(root, "proxy-groups") {
        let Some(mapping) = value.as_mapping() else {
            continue;
        };
        let Some(name) = string(mapping, "name") else {
            continue;
        };
        if string(mapping, "type").is_some_and(|kind| kind.eq_ignore_ascii_case("select"))
            && !name.starts_with(MANAGED_CHAIN_PREFIX)
        {
            let members = mapping
                .get(Value::String("proxies".into()))
                .and_then(Value::as_sequence)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>();
            let controlled = !members.is_empty()
                && members
                    .iter()
                    .all(|member| eligible_names.contains(*member));
            let source_id = source_id(&name);
            candidates.push(ChainCandidate {
                stable_id: stable_proxy_id(profile_id, &source_id, &name),
                source_id,
                name,
                proxy_type: "select".into(),
                kind: ProxyReferenceKind::SelectGroup,
                dialer_supported: controlled,
                exit_supported: false,
                unsupported_reason: Some(if controlled {
                    "exit_requires_inline_node"
                } else {
                    "group_contains_unsupported_member"
                }),
            });
        }
    }
    Ok(candidates)
}

fn reserved_proxy_name(name: &str) -> bool {
    matches!(
        name.trim().to_ascii_uppercase().as_str(),
        "DIRECT" | "REJECT" | "COMPATIBLE"
    )
}

fn validate_store(store: &ChainStore) -> Result<(), AppError> {
    if store.schema_version != STORE_SCHEMA_VERSION || store.definitions.len() > MAX_CHAINS {
        return Err(AppError::ChainInvalid);
    }
    let mut ids = HashSet::new();
    let mut enabled_profiles = HashSet::new();
    for definition in &store.definitions {
        validate_definition(definition)?;
        if !ids.insert(definition.id)
            || (definition.enabled && !enabled_profiles.insert(definition.profile_id))
        {
            return Err(AppError::ChainInvalid);
        }
    }
    Ok(())
}

pub(crate) fn validate_definition(definition: &ChainDefinition) -> Result<(), AppError> {
    let valid_name = !definition.name.trim().is_empty()
        && definition.name.chars().count() <= MAX_NAME_CHARS
        && !definition.name.chars().any(char::is_control);
    if definition.schema_version != CHAIN_SCHEMA_VERSION
        || !valid_name
        || definition.dialer.profile_id != definition.profile_id
        || definition.exit.profile_id != definition.profile_id
        || definition.dialer.stable_id == definition.exit.stable_id
        || definition.dialer.name == definition.exit.name
        || definition.exit.kind != ProxyReferenceKind::Node
        || !valid_reference(&definition.dialer)
        || !valid_reference(&definition.exit)
    {
        return Err(AppError::ChainInvalid);
    }
    Ok(())
}

fn valid_reference(reference: &ProxyReference) -> bool {
    !reference.name.is_empty()
        && reference.name.chars().count() <= 255
        && !reference.name.chars().any(char::is_control)
        && !reference.name.starts_with(MANAGED_CHAIN_PREFIX)
        && reference.stable_id.len() == 32
        && reference
            .stable_id
            .chars()
            .all(|value| value.is_ascii_hexdigit())
        && reference.source_id.chars().count() <= 96
}

fn source_id(name: &str) -> String {
    name.strip_prefix('[')
        .and_then(|value| value.split_once("] "))
        .map(|(source, _)| source.to_owned())
        .unwrap_or_else(|| "active".into())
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;
    use tempfile::tempdir;

    fn profile() -> ProfileId {
        ProfileId::from_str("33333333-3333-4333-8333-333333333333").unwrap()
    }

    #[test]
    fn materializes_a_stable_two_hop_chain_without_mutating_the_exit() {
        let profile_id = profile();
        let mut root: Value = serde_yaml_ng::from_str(
            "proxies:\n  - {name: Dialer, type: ss, server: a}\n  - {name: Exit, type: trojan, server: b}\nproxy-groups:\n  - {name: Main, type: select, proxies: [Exit]}\n",
        ).unwrap();
        let candidates = candidates_from_mapping(profile_id, root.as_mapping().unwrap()).unwrap();
        let reference = |name: &str| {
            let candidate = candidates
                .iter()
                .find(|candidate| candidate.name == name)
                .unwrap();
            ProxyReference {
                profile_id,
                source_id: candidate.source_id.clone(),
                stable_id: candidate.stable_id.clone(),
                name: name.into(),
                kind: ProxyReferenceKind::Node,
            }
        };
        let definition = ChainDefinition {
            schema_version: 1,
            revision: 0,
            id: Uuid::nil(),
            name: "Chain".into(),
            enabled: true,
            profile_id,
            dialer: reference("Dialer"),
            exit: reference("Exit"),
        };
        let group = materialize_chain(root.as_mapping_mut().unwrap(), profile_id, &[definition])
            .unwrap()
            .unwrap();
        let yaml = serde_yaml_ng::to_string(&root).unwrap();
        assert!(yaml.contains("dialer-proxy: Dialer"));
        assert!(yaml.contains(&group));
        assert_eq!(yaml.matches("name: Exit\n").count(), 1);
    }

    #[test]
    fn repository_rejects_two_enabled_chains_for_one_profile() {
        let root = tempdir().unwrap();
        let mut repository = ChainRepository::load(root.path().join("chains.json")).unwrap();
        let profile_id = profile();
        let proxy = |name: &str| ProxyReference {
            profile_id,
            source_id: "active".into(),
            stable_id: stable_proxy_id(profile_id, "active", name),
            name: name.into(),
            kind: ProxyReferenceKind::Node,
        };
        let chain = |id, name: &str| ChainDefinition {
            schema_version: 1,
            revision: 0,
            id,
            name: name.into(),
            enabled: true,
            profile_id,
            dialer: proxy("A"),
            exit: proxy("B"),
        };
        repository.update(0, chain(Uuid::new_v4(), "one")).unwrap();
        assert!(matches!(
            repository.update(1, chain(Uuid::new_v4(), "two")),
            Err(AppError::ChainInvalid)
        ));
    }
}
