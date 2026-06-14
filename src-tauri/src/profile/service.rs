use std::path::PathBuf;

use chrono::{DateTime, Utc};

use crate::{
    error::AppError,
    profile::{
        model::{ProfileId, ProfileRecord},
        repository::ProfileRepository,
    },
};

#[derive(Debug)]
pub struct ProfileService {
    repository: ProfileRepository,
}

impl ProfileService {
    pub(crate) fn load(root: PathBuf) -> Result<Self, AppError> {
        ProfileRepository::load(root).map(Self::new)
    }

    pub(crate) fn new(repository: ProfileRepository) -> Self {
        Self { repository }
    }

    #[allow(dead_code)]
    pub(crate) fn list(&self) -> Vec<ProfileRecord> {
        self.repository.list()
    }

    #[allow(dead_code)]
    pub(crate) fn create_subscription(
        &mut self,
        name: &str,
        source_url: &str,
        update_interval_minutes: u32,
        now: DateTime<Utc>,
    ) -> Result<ProfileRecord, AppError> {
        self.repository
            .create_subscription(name, source_url, update_interval_minutes, now)
    }

    #[allow(dead_code)]
    pub(crate) fn rename(
        &mut self,
        id: ProfileId,
        name: &str,
        now: DateTime<Utc>,
    ) -> Result<ProfileRecord, AppError> {
        self.repository.rename(id, name, now)
    }

    #[allow(dead_code)]
    pub(crate) fn delete(&mut self, id: ProfileId) -> Result<(), AppError> {
        self.repository.delete(id)
    }
}

#[cfg(test)]
mod tests {
    use super::ProfileService;
    use crate::profile::repository::ProfileRepository;
    use tempfile::tempdir;

    #[test]
    fn exposes_an_empty_repository_snapshot() {
        let root = tempdir().unwrap();
        let repository = ProfileRepository::load(root.path().to_path_buf()).unwrap();
        let service = ProfileService::new(repository);

        assert!(service.list().is_empty());
    }
}
