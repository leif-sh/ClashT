use std::{fs, path::PathBuf};

use crate::{
    error::AppError,
    profile::storage::{atomic_write, backup_corrupt_file, recover_interrupted_write},
    routing_overrides::RoutingOverrideSet,
};

#[derive(Debug)]
pub(crate) struct RoutingOverrideRepository {
    path: PathBuf,
    current: RoutingOverrideSet,
}

impl RoutingOverrideRepository {
    pub(crate) fn load(path: PathBuf) -> Result<Self, AppError> {
        recover_interrupted_write(&path)?;
        let current = match fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice::<RoutingOverrideSet>(&bytes) {
                Ok(set) if set.validate_shape().is_ok() => set,
                _ => {
                    backup_corrupt_file(&path)?;
                    return Err(AppError::RoutingOverridesCorrupt);
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                RoutingOverrideSet::default()
            }
            Err(error) => return Err(error.into()),
        };
        let repository = Self { path, current };
        if !repository.path.exists() {
            repository.save(&repository.current)?;
        }
        Ok(repository)
    }

    pub(crate) fn get(&self) -> RoutingOverrideSet {
        self.current.clone()
    }

    pub(crate) fn update(
        &mut self,
        expected_revision: u64,
        mut candidate: RoutingOverrideSet,
    ) -> Result<RoutingOverrideSet, AppError> {
        if expected_revision != self.current.revision || candidate.revision != expected_revision {
            return Err(AppError::RoutingOverridesConflict);
        }
        candidate.validate_shape()?;
        candidate.revision = expected_revision
            .checked_add(1)
            .ok_or(AppError::RoutingOverridesConflict)?;
        self.save(&candidate)?;
        self.current = candidate;
        Ok(self.get())
    }

    fn save(&self, set: &RoutingOverrideSet) -> Result<(), AppError> {
        let bytes =
            serde_json::to_vec_pretty(set).map_err(|_| AppError::RoutingOverridesInvalid)?;
        atomic_write(&self.path, &bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn persists_with_optimistic_revision_checks() {
        let root = tempdir().unwrap();
        let path = root.path().join("routing-overrides.json");
        let mut repository = RoutingOverrideRepository::load(path.clone()).unwrap();
        let saved = repository.update(0, repository.get()).unwrap();
        assert_eq!(saved.revision, 1);
        assert!(matches!(
            repository.update(0, RoutingOverrideSet::default()),
            Err(AppError::RoutingOverridesConflict)
        ));
        assert_eq!(RoutingOverrideRepository::load(path).unwrap().get(), saved);
    }

    #[test]
    fn backs_up_corrupt_state_without_overwriting_it() {
        let root = tempdir().unwrap();
        let path = root.path().join("routing-overrides.json");
        fs::write(&path, b"not json").unwrap();
        assert!(matches!(
            RoutingOverrideRepository::load(path.clone()),
            Err(AppError::RoutingOverridesCorrupt)
        ));
        assert!(!path.exists());
        assert_eq!(
            fs::read(path.with_file_name("routing-overrides.json.corrupt")).unwrap(),
            b"not json"
        );
    }
}
