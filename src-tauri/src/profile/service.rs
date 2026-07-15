use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use tauri::AppHandle;

use crate::{
    error::AppError,
    profile::{
        generator::ConfigGenerator,
        importer::LocalImporter,
        model::{ProfileId, ProfileRecord},
        repository::ProfileRepository,
        subscription::SubscriptionClient,
        validator::ConfigValidator,
    },
};

pub struct ProfileService {
    repository: ProfileRepository,
    subscription_client: SubscriptionClient,
    local_importer: LocalImporter,
}

impl ProfileService {
    pub(crate) fn load(root: PathBuf) -> Result<Self, AppError> {
        let repository = ProfileRepository::load(root)?;
        Self::new(repository)
    }

    pub(crate) fn new(repository: ProfileRepository) -> Result<Self, AppError> {
        Ok(Self {
            repository,
            subscription_client: SubscriptionClient::new()?,
            local_importer: LocalImporter,
        })
    }

    #[allow(dead_code)]
    pub(crate) fn list(&self) -> Vec<ProfileRecord> {
        self.repository.list()
    }

    pub(crate) fn get(&self, id: ProfileId) -> Result<ProfileRecord, AppError> {
        self.repository.get(id)
    }

    pub(crate) fn active_profile_id(&self) -> Option<ProfileId> {
        self.repository.active_profile_id()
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

    pub(crate) fn update_subscription(
        &mut self,
        id: ProfileId,
        source_url: &str,
        update_interval_minutes: u32,
        now: DateTime<Utc>,
    ) -> Result<ProfileRecord, AppError> {
        self.repository
            .update_subscription(id, source_url, update_interval_minutes, now)
    }

    #[allow(dead_code)]
    pub(crate) fn delete(&mut self, id: ProfileId) -> Result<(), AppError> {
        self.repository.delete(id)
    }

    #[allow(dead_code)]
    pub(crate) fn refresh_source(
        &mut self,
        id: ProfileId,
        now: DateTime<Utc>,
    ) -> Result<ProfileRecord, AppError> {
        let source_url = self.repository.subscription_url(id)?;
        let download = self.subscription_client.download(&source_url)?;
        self.repository.stage_subscription_source(
            id,
            &download.body,
            download.usage,
            download.suggested_update_minutes,
            now,
        )
    }

    #[allow(dead_code)]
    pub(crate) fn import_local(
        &mut self,
        name: &str,
        path: &std::path::Path,
        now: DateTime<Utc>,
    ) -> Result<ProfileRecord, AppError> {
        let bytes = self.local_importer.read(path)?;
        self.repository.create_local_source(name, &bytes, now)
    }

    // 生成、真实校验和提交保持串行；任何一步失败都不会改动当前 generated.yaml。
    #[allow(dead_code)]
    pub(crate) fn prepare_candidate(
        &mut self,
        app: &AppHandle,
        id: ProfileId,
        runtime_dir: &Path,
        controller_secret: &str,
        now: DateTime<Utc>,
    ) -> Result<ProfileRecord, AppError> {
        let source = self.repository.candidate_source(id)?;
        let generated = ConfigGenerator::generate(&source, controller_secret)?;
        let candidate_path = self
            .repository
            .stage_generated_config(id, &generated.bytes)?;
        ConfigValidator::validate(app, runtime_dir, &candidate_path)?;
        self.repository
            .commit_validated_config(id, generated.hash, now)
    }
}

#[cfg(test)]
mod tests {
    use super::ProfileService;
    use crate::profile::repository::ProfileRepository;
    use chrono::{TimeZone, Utc};
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn exposes_an_empty_repository_snapshot() {
        let root = tempdir().unwrap();
        let repository = ProfileRepository::load(root.path().to_path_buf()).unwrap();
        let service = ProfileService::new(repository).unwrap();

        assert!(service.list().is_empty());
    }

    #[test]
    fn imports_local_yaml_by_value() {
        let storage = tempdir().unwrap();
        let source_root = tempdir().unwrap();
        let source = source_root.path().join("local.yaml");
        fs::write(&source, "proxies: []").unwrap();
        let repository = ProfileRepository::load(storage.path().to_path_buf()).unwrap();
        let mut service = ProfileService::new(repository).unwrap();
        let now = Utc.with_ymd_and_hms(2026, 6, 14, 1, 0, 0).unwrap();

        let profile = service.import_local("Local", &source, now).unwrap();
        fs::remove_file(source).unwrap();

        assert_eq!(profile.name, "Local");
        assert_eq!(service.list().len(), 1);
    }
}
