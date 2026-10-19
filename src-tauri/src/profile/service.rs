use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use tauri::{AppHandle, Manager};
use uuid::Uuid;

use crate::{
    core::MihomoAdapter,
    error::AppError,
    profile::{
        composite::{build_composite, CompositeBuild, CompositeMemberSource},
        generator::generate_config,
        importer::read_local_profile,
        model::{
            CompositeDefinition, CompositeMember, ProfileId, ProfileRecord, ProfileSourceKind,
            ProfileStatus, COMPOSITE_SCHEMA_VERSION,
        },
        repository::ProfileRepository,
        scheduler::{
            is_permanent, public_error_code, public_error_detail, random_sample,
            retry_after_seconds, retry_at,
        },
        subscription::SubscriptionClient,
        switcher::{rollback_runtime, ActiveConfigTransaction, RuntimeConfigController},
        ImportCandidate,
    },
};

pub struct ProfileService {
    repository: ProfileRepository,
    subscription_client: SubscriptionClient,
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

    pub(crate) fn generated_config_path(&self, id: ProfileId) -> Result<PathBuf, AppError> {
        self.repository.generated_config_path(id)
    }

    pub(crate) fn read_import_file(&self, path: &Path) -> Result<Vec<u8>, AppError> {
        read_local_profile(path)
    }

    pub(crate) fn download_import_source(
        &self,
        app: &AppHandle,
        source_url: &str,
        runtime_dir: &Path,
    ) -> Result<Vec<u8>, AppError> {
        let user_agents = subscription_user_agents(app)?;
        let secret = app.state::<crate::security::ControllerSecret>();
        self.subscription_client
            .download(source_url, &user_agents, runtime_dir, |download| {
                validate_download(app, &download.body, runtime_dir, secret.value(), || {})
            })
            .map(|download| download.body)
    }

    pub(crate) fn duplicate_by_config_hash(&self, hash: &str) -> Option<ProfileRecord> {
        self.repository
            .list()
            .into_iter()
            .find(|profile| profile.config_hash.as_deref() == Some(hash))
    }

    pub(crate) fn suggest_unique_name(&self, requested: &str) -> String {
        let names = self
            .repository
            .list()
            .into_iter()
            .map(|profile| profile.name.to_lowercase())
            .collect::<std::collections::HashSet<_>>();
        if !names.contains(&requested.to_lowercase()) {
            return requested.to_owned();
        }
        (2..=999)
            .map(|index| format!("{requested} ({index})"))
            .find(|candidate| !names.contains(&candidate.to_lowercase()))
            .unwrap_or_else(|| format!("Imported {}", Uuid::new_v4().simple()))
    }

    pub(crate) fn commit_import_candidate(
        &mut self,
        app: &AppHandle,
        candidate: ImportCandidate,
        name: &str,
        runtime_dir: &Path,
        controller_secret: &str,
        now: DateTime<Utc>,
    ) -> Result<ProfileRecord, AppError> {
        let profile = if let Some(source_url) = candidate.source_url.as_deref() {
            let profile = self
                .repository
                .create_subscription(name, source_url, 1440, now)?;
            if let Err(error) = self.repository.stage_subscription_source(
                profile.id,
                &candidate.source,
                Default::default(),
                None,
                now,
            ) {
                let _ = self.repository.delete(profile.id);
                return Err(error);
            }
            profile
        } else {
            self.repository
                .create_local_source(name, &candidate.source, now)?
        };
        match self.prepare_candidate(app, profile.id, runtime_dir, controller_secret, now, || {}) {
            Ok(record) => Ok(record),
            Err(error) => {
                let _ = self.repository.delete(profile.id);
                Err(error)
            }
        }
    }

    pub(crate) fn due_subscription_ids(&self, now: DateTime<Utc>) -> Vec<ProfileId> {
        self.repository.due_subscription_ids(now)
    }

    pub(crate) fn is_due(&self, id: ProfileId, now: DateTime<Utc>) -> bool {
        self.repository.due_subscription_ids(now).contains(&id)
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
        source_url: Option<&str>,
        update_interval_minutes: u32,
        now: DateTime<Utc>,
    ) -> Result<ProfileRecord, AppError> {
        self.repository
            .update_subscription(id, source_url, update_interval_minutes, now)
    }

    pub(crate) fn composite_definition(
        &self,
        id: ProfileId,
    ) -> Result<CompositeDefinition, AppError> {
        self.repository.composite_definition(id)
    }

    pub(crate) fn restore_previous_composite(
        &mut self,
        id: ProfileId,
        now: DateTime<Utc>,
    ) -> Result<ProfileRecord, AppError> {
        self.repository.restore_previous_composite(id, now)
    }

    pub(crate) fn preview_composite(
        &self,
        members: Vec<CompositeMember>,
    ) -> Result<crate::profile::CompositePreview, AppError> {
        let definition = CompositeDefinition {
            schema_version: COMPOSITE_SCHEMA_VERSION,
            profile_id: ProfileId::new(),
            revision: 0,
            members,
        };
        Ok(self.build_composite(&definition)?.preview)
    }

    pub(crate) fn create_composite(
        &mut self,
        app: &AppHandle,
        name: &str,
        members: Vec<CompositeMember>,
        runtime_dir: &Path,
        controller_secret: &str,
        now: DateTime<Utc>,
    ) -> Result<(ProfileRecord, crate::profile::CompositePreview), AppError> {
        let (profile, definition) = self.repository.create_composite(name, members, now)?;
        let result =
            self.prepare_composite(app, &definition, runtime_dir, controller_secret, now, || {});
        match result {
            Ok(result) => Ok(result),
            Err(error) => {
                let _ = self.repository.abort_created_profile(profile.id);
                Err(error)
            }
        }
    }

    pub(crate) fn update_composite(
        &mut self,
        app: &AppHandle,
        id: ProfileId,
        members: Vec<CompositeMember>,
        runtime_dir: &Path,
        controller_secret: &str,
        now: DateTime<Utc>,
    ) -> Result<(ProfileRecord, crate::profile::CompositePreview), AppError> {
        let definition = self.repository.update_composite_definition(id, members)?;
        let result =
            self.prepare_composite(app, &definition, runtime_dir, controller_secret, now, || {});
        if result.is_err() {
            self.repository.discard_composite_candidates(id);
        }
        result
    }

    pub(crate) fn refresh_composite<F>(
        &mut self,
        app: &AppHandle,
        id: ProfileId,
        runtime_dir: &Path,
        controller_secret: &str,
        now: DateTime<Utc>,
        on_progress: F,
    ) -> Result<(ProfileRecord, crate::profile::CompositePreview), AppError>
    where
        F: Fn(&'static str, u8),
    {
        let user_agents = subscription_user_agents(app)?;
        let definition = self.repository.composite_definition(id)?;
        let enabled = definition
            .members
            .iter()
            .filter(|member| member.enabled)
            .count();
        let mut degraded = false;
        for (index, member) in definition
            .members
            .iter()
            .filter(|member| member.enabled)
            .enumerate()
        {
            let profile = self.repository.get(member.profile_id)?;
            if profile.source_kind == ProfileSourceKind::Subscription {
                let percent = 10 + ((index * 45) / enabled.max(1)) as u8;
                on_progress("downloading", percent);
                if self
                    .refresh_with_user_agents(
                        app,
                        member.profile_id,
                        runtime_dir,
                        controller_secret,
                        now,
                        &user_agents,
                        |_, _| {},
                    )
                    .is_err()
                {
                    self.repository.read_generated_config(member.profile_id)?;
                    degraded = true;
                }
            } else if profile.status != ProfileStatus::Ready {
                self.repository.read_generated_config(member.profile_id)?;
                degraded = true;
            }
        }
        on_progress("validating", 70);
        let staged = self
            .repository
            .update_composite_definition(id, definition.members.clone())?;
        let (mut record, preview) =
            self.prepare_composite(app, &staged, runtime_dir, controller_secret, now, || {
                on_progress("retrying_validation", 80)
            })?;
        if degraded {
            record = self.repository.set_composite_status(
                id,
                ProfileStatus::Degraded,
                Some("composite_degraded"),
                now,
            )?;
        }
        Ok((record, preview))
    }

    #[allow(dead_code)]
    pub(crate) fn delete(&mut self, id: ProfileId) -> Result<(), AppError> {
        self.repository.delete(id)
    }

    #[allow(dead_code)]
    pub(crate) fn switch_profile<C: RuntimeConfigController>(
        &mut self,
        id: ProfileId,
        active_path: &Path,
        previous_active_path: &Path,
        controller: &mut C,
    ) -> Result<ProfileRecord, AppError> {
        let candidate_path = self.repository.generated_config_path(id)?;
        self.switch_profile_candidate(
            id,
            &candidate_path,
            active_path,
            previous_active_path,
            controller,
        )
    }

    pub(crate) fn switch_profile_candidate<C: RuntimeConfigController>(
        &mut self,
        id: ProfileId,
        candidate_path: &Path,
        active_path: &Path,
        previous_active_path: &Path,
        controller: &mut C,
    ) -> Result<ProfileRecord, AppError> {
        self.repository.generated_config_path(id)?;
        let transaction =
            ActiveConfigTransaction::begin(active_path, previous_active_path, candidate_path)?;
        let was_running = controller.is_running();

        if was_running {
            if let Err(error) = controller.reload_active_config() {
                rollback_runtime(&transaction, controller)?;
                return Err(error);
            }
        }

        match self.repository.set_active_profile(id) {
            Ok(profile) => Ok(profile),
            Err(error) => {
                rollback_runtime(&transaction, controller)?;
                Err(error)
            }
        }
    }

    pub(crate) fn apply_active_runtime_candidate<C, F>(
        &mut self,
        id: ProfileId,
        candidate_path: &Path,
        active_path: &Path,
        previous_active_path: &Path,
        controller: &mut C,
        commit_settings: F,
    ) -> Result<ProfileRecord, AppError>
    where
        C: RuntimeConfigController,
        F: FnOnce() -> Result<(), AppError>,
    {
        if self.active_profile_id() != Some(id) {
            return Err(AppError::ProfileRequired);
        }
        let profile = self.repository.get(id)?;
        let transaction =
            ActiveConfigTransaction::begin(active_path, previous_active_path, candidate_path)?;
        if controller.is_running() {
            if let Err(error) = controller.reload_active_config() {
                rollback_runtime(&transaction, controller)?;
                return Err(error);
            }
        }
        if let Err(error) = commit_settings() {
            rollback_runtime(&transaction, controller)?;
            return Err(error);
        }
        Ok(profile)
    }

    pub(crate) fn refresh_and_prepare<F>(
        &mut self,
        app: &AppHandle,
        id: ProfileId,
        runtime_dir: &Path,
        controller_secret: &str,
        now: DateTime<Utc>,
        on_progress: F,
    ) -> Result<ProfileRecord, AppError>
    where
        F: Fn(&'static str, u8),
    {
        let user_agents = subscription_user_agents(app)?;
        self.refresh_with_user_agents(
            app,
            id,
            runtime_dir,
            controller_secret,
            now,
            &user_agents,
            on_progress,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn refresh_with_user_agents<F>(
        &mut self,
        app: &AppHandle,
        id: ProfileId,
        runtime_dir: &Path,
        controller_secret: &str,
        now: DateTime<Utc>,
        user_agents: &[String],
        on_progress: F,
    ) -> Result<ProfileRecord, AppError>
    where
        F: Fn(&'static str, u8),
    {
        let result = (|| {
            let source_url = self.repository.subscription_url(id)?;
            let download = self.subscription_client.download(
                &source_url,
                user_agents,
                runtime_dir,
                |download| {
                    on_progress("validating", 60);
                    validate_download(app, &download.body, runtime_dir, controller_secret, || {
                        on_progress("retrying_validation", 70)
                    })
                },
            )?;
            self.repository.stage_subscription_source(
                id,
                &download.body,
                download.usage,
                download.suggested_update_minutes,
                now,
            )?;
            let generated = generate_config(&download.body, controller_secret)?;
            self.repository
                .stage_generated_config(id, &generated.bytes)?;
            self.repository
                .commit_validated_config(id, generated.hash, now)
        })();
        match result {
            Ok(profile) => Ok(profile),
            Err(error) => {
                self.record_update_error(id, &error, now, random_sample())?;
                Err(error)
            }
        }
    }

    pub(crate) fn record_update_error(
        &mut self,
        id: ProfileId,
        error: &AppError,
        now: DateTime<Utc>,
        jitter_sample: u32,
    ) -> Result<ProfileRecord, AppError> {
        let current = self.repository.get(id)?;
        let failures = current.consecutive_failures.saturating_add(1);
        let next = (!is_permanent(error))
            .then(|| retry_at(now, failures, jitter_sample, retry_after_seconds(error)));
        self.repository.record_update_failure(
            id,
            now,
            public_error_code(error),
            public_error_detail(error),
            next,
        )
    }

    #[allow(dead_code)]
    pub(crate) fn import_local(
        &mut self,
        name: &str,
        path: &std::path::Path,
        now: DateTime<Utc>,
    ) -> Result<ProfileRecord, AppError> {
        let bytes = read_local_profile(path)?;
        self.repository.create_local_source(name, &bytes, now)
    }

    // 生成、真实校验和提交保持串行；任何一步失败都不会改动当前 generated.yaml。
    #[allow(dead_code)]
    pub(crate) fn prepare_candidate<F>(
        &mut self,
        app: &AppHandle,
        id: ProfileId,
        runtime_dir: &Path,
        controller_secret: &str,
        now: DateTime<Utc>,
        on_validation_retry: F,
    ) -> Result<ProfileRecord, AppError>
    where
        F: FnOnce(),
    {
        let source = self.repository.candidate_source(id)?;
        let generated = generate_config(&source, controller_secret)?;
        let candidate_path = self
            .repository
            .stage_generated_config(id, &generated.bytes)?;
        MihomoAdapter::test_config_with_retry(
            app,
            runtime_dir,
            &candidate_path,
            on_validation_retry,
        )?;
        self.repository
            .commit_validated_config(id, generated.hash, now)
    }

    fn build_composite(
        &self,
        definition: &CompositeDefinition,
    ) -> Result<CompositeBuild, AppError> {
        let loaded = definition
            .members
            .iter()
            .map(|member| {
                Ok((
                    member,
                    self.repository.profile_directory(member.profile_id)?,
                    self.repository.read_generated_config(member.profile_id)?,
                ))
            })
            .collect::<Result<Vec<_>, AppError>>()?;
        let sources = loaded
            .iter()
            .map(|(member, directory, generated)| CompositeMemberSource {
                member,
                profile_dir: directory,
                generated,
            })
            .collect();
        build_composite(definition, sources)
    }

    fn prepare_composite<F>(
        &mut self,
        app: &AppHandle,
        definition: &CompositeDefinition,
        runtime_dir: &Path,
        controller_secret: &str,
        now: DateTime<Utc>,
        on_validation_retry: F,
    ) -> Result<(ProfileRecord, crate::profile::CompositePreview), AppError>
    where
        F: FnOnce(),
    {
        let build = self.build_composite(definition)?;
        let generated = generate_config(&build.source, controller_secret)?;
        self.repository
            .stage_composite_source(definition.profile_id, &build.source)?;
        let candidate = self
            .repository
            .stage_generated_config(definition.profile_id, &generated.bytes)?;
        MihomoAdapter::test_config_with_retry(app, runtime_dir, &candidate, on_validation_retry)?;
        let record =
            self.repository
                .commit_validated_config(definition.profile_id, generated.hash, now)?;
        Ok((record, build.preview))
    }
}

fn subscription_user_agents(app: &AppHandle) -> Result<Vec<String>, AppError> {
    Ok(app
        .state::<std::sync::Mutex<crate::settings::SettingsRepository>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .get()
        .subscription_user_agents)
}

fn validate_download<F: FnOnce()>(
    app: &AppHandle,
    body: &[u8],
    runtime_dir: &Path,
    secret: &str,
    on_retry: F,
) -> Result<(), AppError> {
    let generated = generate_config(body, secret)?;
    let path = runtime_dir.join(format!("subscription-check-{}.yaml", Uuid::new_v4()));
    crate::profile::storage::atomic_write(&path, &generated.bytes)?;
    let result = MihomoAdapter::test_config_with_retry(app, runtime_dir, &path, on_retry);
    std::fs::remove_file(&path)?;
    result
}

#[cfg(test)]
mod tests {
    use super::ProfileService;
    use crate::{
        error::AppError,
        profile::{repository::ProfileRepository, switcher::RuntimeConfigController},
    };
    use chrono::{TimeZone, Utc};
    use std::{collections::VecDeque, fs};
    use tempfile::tempdir;

    #[test]
    fn exposes_an_empty_repository_snapshot() {
        let root = tempdir().unwrap();
        let repository = ProfileRepository::load(root.path().to_path_buf()).unwrap();
        let service = ProfileService::new(repository).unwrap();

        assert!(service.list().is_empty());
    }

    #[test]
    fn configuration_failures_keep_automatic_updates_on_backoff() {
        let root = tempdir().unwrap();
        let repository = ProfileRepository::load(root.path().to_path_buf()).unwrap();
        let mut service = ProfileService::new(repository).unwrap();
        let now = Utc.with_ymd_and_hms(2026, 7, 23, 1, 0, 0).unwrap();
        let profile = service
            .create_subscription("Primary", "https://example.com/sub", 60, now)
            .unwrap();

        let failed = service
            .record_update_error(
                profile.id,
                &AppError::CoreConfigTestFailed("proxy 0 has invalid cipher".to_string()),
                now,
                0,
            )
            .unwrap();

        assert_eq!(
            failed.next_update_at,
            Some(now + chrono::Duration::seconds(60))
        );
        assert!(failed.update_paused_reason.is_none());
        assert_eq!(
            failed.last_error_detail.as_deref(),
            Some("proxy 0 has invalid cipher")
        );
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

    struct FakeController {
        running: bool,
        reloads: VecDeque<Result<(), AppError>>,
        marked_error: bool,
    }

    impl FakeController {
        fn stopped() -> Self {
            Self {
                running: false,
                reloads: VecDeque::new(),
                marked_error: false,
            }
        }

        fn running(reloads: Vec<Result<(), AppError>>) -> Self {
            Self {
                running: true,
                reloads: reloads.into(),
                marked_error: false,
            }
        }
    }

    impl RuntimeConfigController for FakeController {
        fn is_running(&self) -> bool {
            self.running
        }

        fn reload_active_config(&mut self) -> Result<(), AppError> {
            self.reloads.pop_front().unwrap_or(Ok(()))
        }

        fn mark_config_error(&mut self) {
            self.marked_error = true;
        }
    }

    fn ready_profile(
        repository: &mut ProfileRepository,
        name: &str,
        bytes: &[u8],
    ) -> crate::profile::ProfileRecord {
        let now = Utc.with_ymd_and_hms(2026, 6, 14, 1, 0, 0).unwrap();
        let profile = repository.create_local_source(name, bytes, now).unwrap();
        repository
            .stage_generated_config(profile.id, bytes)
            .unwrap();
        repository
            .commit_validated_config(profile.id, format!("hash-{name}"), now)
            .unwrap()
    }

    #[test]
    fn stopped_switch_commits_without_starting_or_reloading_core() {
        let storage = tempdir().unwrap();
        let runtime = tempdir().unwrap();
        let mut repository = ProfileRepository::load(storage.path().to_path_buf()).unwrap();
        let old = ready_profile(&mut repository, "Old", b"profile: old");
        let target = ready_profile(&mut repository, "Target", b"profile: target");
        repository.set_active_profile(old.id).unwrap();
        let mut service = ProfileService::new(repository).unwrap();
        let mut controller = FakeController::stopped();
        let active = runtime.path().join("active.yaml");
        let previous = runtime.path().join("previous-active.yaml");
        fs::write(&active, "profile: old").unwrap();

        service
            .switch_profile(target.id, &active, &previous, &mut controller)
            .unwrap();

        assert_eq!(service.active_profile_id(), Some(target.id));
        assert_eq!(fs::read_to_string(active).unwrap(), "profile: target");
        assert_eq!(fs::read_to_string(previous).unwrap(), "profile: old");
        assert!(controller.reloads.is_empty());
        assert!(service.delete(target.id).is_err());
        service.delete(old.id).unwrap();
    }

    #[test]
    fn failed_hot_reload_restores_old_profile_and_runtime_config() {
        let storage = tempdir().unwrap();
        let runtime = tempdir().unwrap();
        let mut repository = ProfileRepository::load(storage.path().to_path_buf()).unwrap();
        let old = ready_profile(&mut repository, "Old", b"profile: old");
        let target = ready_profile(&mut repository, "Target", b"profile: target");
        repository.set_active_profile(old.id).unwrap();
        let mut service = ProfileService::new(repository).unwrap();
        let active = runtime.path().join("active.yaml");
        let previous = runtime.path().join("previous-active.yaml");
        fs::write(&active, "profile: old").unwrap();
        let mut controller = FakeController::running(vec![Err(AppError::CoreReloadFailed), Ok(())]);

        let error = service
            .switch_profile(target.id, &active, &previous, &mut controller)
            .unwrap_err();

        assert!(matches!(error, AppError::CoreReloadFailed));
        assert_eq!(service.active_profile_id(), Some(old.id));
        assert_eq!(fs::read_to_string(active).unwrap(), "profile: old");
        assert!(!controller.marked_error);
    }

    #[test]
    fn failed_rollback_marks_the_core_as_errored() {
        let storage = tempdir().unwrap();
        let runtime = tempdir().unwrap();
        let mut repository = ProfileRepository::load(storage.path().to_path_buf()).unwrap();
        let old = ready_profile(&mut repository, "Old", b"profile: old");
        let target = ready_profile(&mut repository, "Target", b"profile: target");
        repository.set_active_profile(old.id).unwrap();
        let mut service = ProfileService::new(repository).unwrap();
        let active = runtime.path().join("active.yaml");
        let previous = runtime.path().join("previous-active.yaml");
        fs::write(&active, "profile: old").unwrap();
        let mut controller = FakeController::running(vec![
            Err(AppError::CoreReloadFailed),
            Err(AppError::CoreReloadFailed),
        ]);

        let error = service
            .switch_profile(target.id, &active, &previous, &mut controller)
            .unwrap_err();

        assert!(matches!(error, AppError::ProfileRollbackFailed));
        assert_eq!(service.active_profile_id(), Some(old.id));
        assert!(controller.marked_error);
    }

    #[test]
    fn runtime_policy_commit_failure_restores_active_config_and_running_core() {
        let storage = tempdir().unwrap();
        let runtime = tempdir().unwrap();
        let mut repository = ProfileRepository::load(storage.path().to_path_buf()).unwrap();
        let active_profile = ready_profile(&mut repository, "Active", b"profile: generated");
        repository.set_active_profile(active_profile.id).unwrap();
        let mut service = ProfileService::new(repository).unwrap();
        let active = runtime.path().join("active.yaml");
        let previous = runtime.path().join("previous-active.yaml");
        let candidate = runtime.path().join("candidate-active.yaml");
        fs::write(&active, "profile: old-runtime").unwrap();
        fs::write(&candidate, "profile: new-runtime").unwrap();
        let mut controller = FakeController::running(vec![Ok(()), Ok(())]);

        let error = service
            .apply_active_runtime_candidate(
                active_profile.id,
                &candidate,
                &active,
                &previous,
                &mut controller,
                || Err(AppError::InvalidNetworkSettings),
            )
            .unwrap_err();

        assert!(matches!(error, AppError::InvalidNetworkSettings));
        assert_eq!(fs::read_to_string(active).unwrap(), "profile: old-runtime");
        assert!(controller.reloads.is_empty());
        assert!(!controller.marked_error);
    }

    #[test]
    fn stopped_runtime_policy_commit_does_not_start_or_reload_core() {
        let storage = tempdir().unwrap();
        let runtime = tempdir().unwrap();
        let mut repository = ProfileRepository::load(storage.path().to_path_buf()).unwrap();
        let active_profile = ready_profile(&mut repository, "Active", b"profile: generated");
        repository.set_active_profile(active_profile.id).unwrap();
        let mut service = ProfileService::new(repository).unwrap();
        let active = runtime.path().join("active.yaml");
        let previous = runtime.path().join("previous-active.yaml");
        let candidate = runtime.path().join("candidate-active.yaml");
        fs::write(&active, "profile: old-runtime").unwrap();
        fs::write(&candidate, "profile: new-runtime").unwrap();
        let mut controller = FakeController::stopped();

        service
            .apply_active_runtime_candidate(
                active_profile.id,
                &candidate,
                &active,
                &previous,
                &mut controller,
                || Ok(()),
            )
            .unwrap();

        assert_eq!(fs::read_to_string(active).unwrap(), "profile: new-runtime");
        assert!(controller.reloads.is_empty());
    }
}
