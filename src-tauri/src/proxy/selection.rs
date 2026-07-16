use std::{collections::HashMap, fs, path::PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::{
    error::AppError,
    profile::{
        storage::{atomic_write, backup_corrupt_file},
        ProfileId,
    },
    proxy::ProxyGroup,
};

const SELECTION_SCHEMA_VERSION: u16 = 1;
const RECENT_LIMIT: usize = 8;

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct ProfileSelections {
    pub(crate) groups: HashMap<String, String>,
    pub(crate) recent: Vec<RecentSelection>,
    pub(crate) updated_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct RecentSelection {
    pub(crate) group: String,
    pub(crate) node: String,
    pub(crate) selected_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct SelectionStore {
    schema_version: u16,
    profiles: HashMap<ProfileId, ProfileSelections>,
}

pub(crate) fn replay_selections(
    core: &crate::core::CoreManager,
    repository: &mut SelectionRepository,
    profile_id: ProfileId,
) {
    for (group, node) in repository.get(profile_id).groups {
        match core.select_proxy(&group, &node) {
            Ok(()) => {}
            Err(
                AppError::ProxyGroupNotFound
                | AppError::ProxyNodeNotFound
                | AppError::ProxyGroupNotSelectable,
            ) => {
                let _ = repository.remove_group(profile_id, &group);
            }
            Err(_) => {}
        }
    }
}

impl Default for SelectionStore {
    fn default() -> Self {
        Self {
            schema_version: SELECTION_SCHEMA_VERSION,
            profiles: HashMap::new(),
        }
    }
}

#[derive(Debug)]
pub(crate) struct SelectionRepository {
    path: PathBuf,
    store: SelectionStore,
}

impl SelectionRepository {
    pub(crate) fn load(path: PathBuf) -> Result<Self, AppError> {
        let store = match fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice::<SelectionStore>(&bytes) {
                Ok(store) if store.schema_version == SELECTION_SCHEMA_VERSION => store,
                _ => {
                    backup_corrupt_file(&path)?;
                    SelectionStore::default()
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => SelectionStore::default(),
            Err(error) => return Err(error.into()),
        };
        let repository = Self { path, store };
        repository.save(&repository.store)?;
        Ok(repository)
    }

    pub(crate) fn get(&self, profile_id: ProfileId) -> ProfileSelections {
        self.store
            .profiles
            .get(&profile_id)
            .cloned()
            .unwrap_or_default()
    }

    pub(crate) fn record(
        &mut self,
        profile_id: ProfileId,
        group: &str,
        node: &str,
        now: DateTime<Utc>,
    ) -> Result<(), AppError> {
        let mut next = self.store.clone();
        let selections = next.profiles.entry(profile_id).or_default();
        selections.groups.insert(group.into(), node.into());
        selections
            .recent
            .retain(|recent| recent.group != group || recent.node != node);
        selections.recent.insert(
            0,
            RecentSelection {
                group: group.into(),
                node: node.into(),
                selected_at: now,
            },
        );
        selections.recent.truncate(RECENT_LIMIT);
        selections.updated_at = Some(now);
        self.save(&next)?;
        self.store = next;
        Ok(())
    }

    pub(crate) fn remove_group(
        &mut self,
        profile_id: ProfileId,
        group: &str,
    ) -> Result<(), AppError> {
        let mut next = self.store.clone();
        if let Some(selections) = next.profiles.get_mut(&profile_id) {
            selections.groups.remove(group);
            selections.recent.retain(|recent| recent.group != group);
        }
        self.save(&next)?;
        self.store = next;
        Ok(())
    }

    pub(crate) fn remove_profile(&mut self, profile_id: ProfileId) -> Result<(), AppError> {
        let mut next = self.store.clone();
        next.profiles.remove(&profile_id);
        self.save(&next)?;
        self.store = next;
        Ok(())
    }

    pub(crate) fn retain_valid(
        &mut self,
        profile_id: ProfileId,
        groups: &[ProxyGroup],
    ) -> Result<(), AppError> {
        let mut next = self.store.clone();
        let Some(selections) = next.profiles.get_mut(&profile_id) else {
            return Ok(());
        };
        let valid = |group_name: &str, node_name: &str| {
            groups.iter().any(|group| {
                group.name == group_name
                    && group.selectable
                    && group.nodes.iter().any(|node| node.name == node_name)
            })
        };
        let before = selections.groups.len() + selections.recent.len();
        selections.groups.retain(|group, node| valid(group, node));
        selections
            .recent
            .retain(|recent| valid(&recent.group, &recent.node));
        if before == selections.groups.len() + selections.recent.len() {
            return Ok(());
        }
        self.save(&next)?;
        self.store = next;
        Ok(())
    }

    fn save(&self, store: &SelectionStore) -> Result<(), AppError> {
        let bytes =
            serde_json::to_vec_pretty(store).map_err(|_| AppError::ProfileStorageInvalid)?;
        atomic_write(&self.path, &bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::SelectionRepository;
    use crate::{
        profile::ProfileId,
        proxy::{ProxyAvailability, ProxyGroup, ProxyGroupKind, ProxyNode},
    };
    use chrono::{Duration, TimeZone, Utc};
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn persists_isolated_profiles_and_bounds_recent_items() {
        let root = tempdir().unwrap();
        let path = root.path().join("selections.json");
        let first = ProfileId::new();
        let second = ProfileId::new();
        let now = Utc.with_ymd_and_hms(2026, 7, 16, 3, 0, 0).unwrap();
        let mut repository = SelectionRepository::load(path.clone()).unwrap();
        for index in 0..10 {
            repository
                .record(
                    first,
                    "Select",
                    &format!("Node {index}"),
                    now + Duration::seconds(index),
                )
                .unwrap();
        }
        repository.record(second, "Select", "Other", now).unwrap();

        let reloaded = SelectionRepository::load(path).unwrap();
        assert_eq!(reloaded.get(first).groups["Select"], "Node 9");
        assert_eq!(reloaded.get(first).recent.len(), 8);
        assert_eq!(reloaded.get(first).recent[0].node, "Node 9");
        assert_eq!(reloaded.get(second).groups["Select"], "Other");
    }

    #[test]
    fn corrupt_store_is_backed_up_and_recovered_empty() {
        let root = tempdir().unwrap();
        let path = root.path().join("selections.json");
        fs::write(&path, "{broken").unwrap();

        let repository = SelectionRepository::load(path.clone()).unwrap();
        assert!(repository.get(ProfileId::new()).groups.is_empty());
        assert!(root.path().join("selections.json.corrupt").is_file());
    }

    #[test]
    fn profile_removal_cleans_selection_state() {
        let root = tempdir().unwrap();
        let path = root.path().join("selections.json");
        let id = ProfileId::new();
        let now = Utc.with_ymd_and_hms(2026, 7, 16, 3, 0, 0).unwrap();
        let mut repository = SelectionRepository::load(path).unwrap();
        repository.record(id, "Select", "Node", now).unwrap();
        repository.remove_profile(id).unwrap();
        assert!(repository.get(id).groups.is_empty());
    }

    #[test]
    fn catalog_validation_removes_stale_groups_and_recent_items() {
        let root = tempdir().unwrap();
        let id = ProfileId::new();
        let now = Utc.with_ymd_and_hms(2026, 7, 16, 3, 0, 0).unwrap();
        let mut repository =
            SelectionRepository::load(root.path().join("selections.json")).unwrap();
        repository.record(id, "Select", "Removed", now).unwrap();
        let groups = vec![ProxyGroup {
            name: "Select".into(),
            kind: ProxyGroupKind::Select,
            current: None,
            selectable: true,
            nodes: vec![ProxyNode {
                name: "Available".into(),
                proxy_type: "ss".into(),
                delay_ms: None,
                availability: ProxyAvailability::Unknown,
            }],
        }];

        repository.retain_valid(id, &groups).unwrap();
        assert!(repository.get(id).groups.is_empty());
        assert!(repository.get(id).recent.is_empty());
    }
}
