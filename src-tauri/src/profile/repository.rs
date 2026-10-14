use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    str::FromStr,
};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{
    error::AppError,
    profile::{
        model::{
            CompositeDefinition, CompositeMember, PrivateProfileRecord, ProfileId, ProfileIndex,
            ProfileRecord, ProfileSourceKind, ProfileStatus, SubscriptionUsage,
            COMPOSITE_SCHEMA_VERSION, PROFILE_SCHEMA_VERSION,
        },
        redaction::mask_url,
        storage::{atomic_write, backup_corrupt_file, recover_interrupted_write},
    },
    security::restrict_sensitive_file,
};

#[derive(Debug)]
pub(crate) struct ProfileRepository {
    root: PathBuf,
    index_path: PathBuf,
    index: ProfileIndex,
}

impl ProfileRepository {
    pub(crate) fn load(root: PathBuf) -> Result<Self, AppError> {
        fs::create_dir_all(&root)?;
        let index_path = root.join("index.json");
        recover_interrupted_write(&index_path)?;
        let mut migrated = false;
        let index = match fs::read(&index_path) {
            Ok(bytes) => match serde_json::from_slice::<ProfileIndex>(&bytes) {
                Ok(mut index) => {
                    if index.schema_version == 1 {
                        index.schema_version = PROFILE_SCHEMA_VERSION;
                        migrated = true;
                    }
                    match validate_index(&index) {
                        Ok(()) => index,
                        Err(AppError::ProfileIndexCorrupt) => {
                            backup_corrupt_file(&index_path)?;
                            return Err(AppError::ProfileIndexCorrupt);
                        }
                        Err(error) => return Err(error),
                    }
                }
                Err(_) => {
                    backup_corrupt_file(&index_path)?;
                    return Err(AppError::ProfileIndexCorrupt);
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                if has_profile_directories(&root)? {
                    return Err(AppError::ProfileStorageInvalid);
                }
                ProfileIndex::default()
            }
            Err(error) => return Err(error.into()),
        };
        recover_profile_directories(&root, &index)?;
        recover_config_commits(&root, &index)?;

        let repository = Self {
            root,
            index_path,
            index,
        };
        if !repository.index_path.exists() || migrated {
            repository.save_index(&repository.index)?;
        }
        Ok(repository)
    }

    pub(crate) fn list(&self) -> Vec<ProfileRecord> {
        self.index.profiles.clone()
    }

    pub(crate) fn get(&self, id: ProfileId) -> Result<ProfileRecord, AppError> {
        self.index
            .profiles
            .iter()
            .find(|profile| profile.id == id)
            .cloned()
            .ok_or(AppError::ProfileNotFound)
    }

    pub(crate) fn active_profile_id(&self) -> Option<ProfileId> {
        self.index.active_profile_id
    }

    pub(crate) fn generated_config_path(&self, id: ProfileId) -> Result<PathBuf, AppError> {
        let profile = self.get(id)?;
        let runnable = profile.status == ProfileStatus::Ready
            || (profile.source_kind == ProfileSourceKind::Composite
                && profile.status == ProfileStatus::Degraded);
        if !runnable || profile.config_version == 0 {
            return Err(AppError::ProfileRequired);
        }
        let path = self.profile_dir(id).join("generated.yaml");
        path.is_file()
            .then_some(path)
            .ok_or(AppError::ProfileRequired)
    }

    pub(crate) fn set_active_profile(&mut self, id: ProfileId) -> Result<ProfileRecord, AppError> {
        let profile = self.get(id)?;
        self.generated_config_path(id)?;
        let mut next = self.index.clone();
        next.active_profile_id = Some(id);
        self.save_index(&next)?;
        self.index = next;
        Ok(profile)
    }

    pub(crate) fn candidate_source(&self, id: ProfileId) -> Result<Vec<u8>, AppError> {
        self.ensure_profile_exists(id)?;
        fs::read(self.profile_dir(id).join("source.candidate.yaml")).map_err(AppError::from)
    }

    pub(crate) fn stage_generated_config(
        &self,
        id: ProfileId,
        bytes: &[u8],
    ) -> Result<PathBuf, AppError> {
        self.ensure_profile_exists(id)?;
        let path = self.profile_dir(id).join("generated.candidate.yaml");
        atomic_write(&path, bytes)?;
        Ok(path)
    }

    pub(crate) fn profile_directory(&self, id: ProfileId) -> Result<PathBuf, AppError> {
        self.ensure_profile_exists(id)?;
        Ok(self.profile_dir(id))
    }

    pub(crate) fn read_generated_config(&self, id: ProfileId) -> Result<Vec<u8>, AppError> {
        let profile = self.get(id)?;
        if profile.config_version == 0 {
            return Err(AppError::CompositeMemberUnready);
        }
        let path = self.profile_dir(id).join("generated.yaml");
        if !path.is_file() {
            return Err(AppError::CompositeMemberUnready);
        }
        fs::read(path).map_err(AppError::from)
    }

    pub(crate) fn discard_composite_candidates(&self, id: ProfileId) {
        for name in [
            "composite.candidate.json",
            "source.candidate.yaml",
            "generated.candidate.yaml",
        ] {
            let _ = fs::remove_file(self.profile_dir(id).join(name));
        }
    }

    pub(crate) fn abort_created_profile(&mut self, id: ProfileId) -> Result<(), AppError> {
        let mut next = self.index.clone();
        next.profiles.retain(|profile| profile.id != id);
        self.save_index(&next)?;
        self.index = next;
        let _ = fs::remove_dir_all(self.profile_dir(id));
        Ok(())
    }

    pub(crate) fn set_composite_status(
        &mut self,
        id: ProfileId,
        status: crate::profile::model::ProfileStatus,
        error: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<ProfileRecord, AppError> {
        let mut next = self.index.clone();
        let profile = next
            .profiles
            .iter_mut()
            .find(|profile| profile.id == id)
            .ok_or(AppError::ProfileNotFound)?;
        if profile.source_kind != ProfileSourceKind::Composite {
            return Err(AppError::CompositeInvalid);
        }
        profile.status = status;
        profile.last_error = error.map(str::to_owned);
        profile.updated_at = now;
        let record = profile.clone();
        self.save_index(&next)?;
        self.index = next;
        Ok(record)
    }

    pub(crate) fn create_composite(
        &mut self,
        name: &str,
        members: Vec<CompositeMember>,
        now: DateTime<Utc>,
    ) -> Result<(ProfileRecord, CompositeDefinition), AppError> {
        let name = validate_name(name)?;
        self.ensure_unique_name(&name, None)?;
        let member_count = u16::try_from(members.len()).map_err(|_| AppError::CompositeInvalid)?;
        let profile = ProfileRecord::composite(name, member_count, now);
        let definition = CompositeDefinition {
            schema_version: COMPOSITE_SCHEMA_VERSION,
            profile_id: profile.id,
            revision: 1,
            members,
        };
        crate::profile::composite::validate_definition(&definition, profile.id)?;
        self.validate_composite_members(&definition)?;
        let profile_dir = self.profile_dir(profile.id);
        fs::create_dir(&profile_dir)?;
        let result = (|| {
            self.stage_composite_definition(&definition)?;
            let mut next = self.index.clone();
            next.profiles.push(profile.clone());
            self.save_index(&next)?;
            self.index = next;
            Ok((profile.clone(), definition.clone()))
        })();
        if result.is_err() {
            let _ = fs::remove_dir_all(profile_dir);
        }
        result
    }

    pub(crate) fn update_composite_definition(
        &mut self,
        id: ProfileId,
        members: Vec<CompositeMember>,
    ) -> Result<CompositeDefinition, AppError> {
        let current = self.get(id)?;
        if current.source_kind != ProfileSourceKind::Composite {
            return Err(AppError::CompositeInvalid);
        }
        let previous = self.composite_definition(id)?;
        let definition = CompositeDefinition {
            schema_version: COMPOSITE_SCHEMA_VERSION,
            profile_id: id,
            revision: previous
                .revision
                .checked_add(1)
                .ok_or(AppError::CompositeInvalid)?,
            members,
        };
        crate::profile::composite::validate_definition(&definition, id)?;
        self.validate_composite_members(&definition)?;
        self.stage_composite_definition(&definition)?;
        Ok(definition)
    }

    pub(crate) fn composite_definition(
        &self,
        id: ProfileId,
    ) -> Result<CompositeDefinition, AppError> {
        let profile = self.get(id)?;
        if profile.source_kind != ProfileSourceKind::Composite {
            return Err(AppError::CompositeInvalid);
        }
        let bytes = fs::read(self.profile_dir(id).join("composite.json"))?;
        let definition: CompositeDefinition =
            serde_json::from_slice(&bytes).map_err(|_| AppError::CompositeInvalid)?;
        crate::profile::composite::validate_definition(&definition, id)?;
        Ok(definition)
    }

    fn stage_composite_definition(&self, definition: &CompositeDefinition) -> Result<(), AppError> {
        let bytes =
            serde_json::to_vec_pretty(definition).map_err(|_| AppError::CompositeInvalid)?;
        atomic_write(
            &self
                .profile_dir(definition.profile_id)
                .join("composite.candidate.json"),
            &bytes,
        )
    }

    pub(crate) fn stage_composite_source(
        &self,
        id: ProfileId,
        bytes: &[u8],
    ) -> Result<(), AppError> {
        self.ensure_profile_exists(id)?;
        atomic_write(&self.profile_dir(id).join("source.candidate.yaml"), bytes)
    }

    fn validate_composite_members(&self, definition: &CompositeDefinition) -> Result<(), AppError> {
        for member in &definition.members {
            let profile = self
                .index
                .profiles
                .iter()
                .find(|profile| profile.id == member.profile_id)
                .ok_or(AppError::CompositeMemberMissing)?;
            if profile.source_kind == ProfileSourceKind::Composite {
                return Err(AppError::CompositeInvalid);
            }
            if member.enabled
                && (profile.config_version == 0
                    || !self
                        .profile_dir(profile.id)
                        .join("generated.yaml")
                        .is_file())
            {
                return Err(AppError::CompositeMemberUnready);
            }
        }
        Ok(())
    }

    // 私有记录必须先安全落盘，公共索引最后提交；任一步失败都会删除本次创建的目录。
    pub(crate) fn create_subscription(
        &mut self,
        name: &str,
        source_url: &str,
        user_agent: &str,
        update_interval_minutes: u32,
        now: DateTime<Utc>,
    ) -> Result<ProfileRecord, AppError> {
        let name = validate_name(name)?;
        validate_update_interval(update_interval_minutes)?;
        self.ensure_unique_name(&name, None)?;
        let masked = mask_url(source_url)?;
        let mut profile = ProfileRecord::subscription(name, masked, update_interval_minutes, now);
        profile.subscription_user_agent = Some(user_agent.to_string());
        let profile_dir = self.profile_dir(profile.id);
        let private_path = profile_dir.join("private.json");
        fs::create_dir(&profile_dir)?;

        let result = (|| {
            let private = PrivateProfileRecord::subscription(source_url.to_string());
            let private_bytes =
                serde_json::to_vec_pretty(&private).map_err(|_| AppError::ProfileStorageInvalid)?;
            atomic_write(&private_path, &private_bytes)?;
            restrict_sensitive_file(&private_path)?;

            let mut next = self.index.clone();
            next.profiles.push(profile.clone());
            self.save_index(&next)?;
            self.index = next;
            Ok(profile.clone())
        })();

        if result.is_err() {
            let _ = fs::remove_dir_all(profile_dir);
        }
        result
    }

    pub(crate) fn rename(
        &mut self,
        id: ProfileId,
        name: &str,
        now: DateTime<Utc>,
    ) -> Result<ProfileRecord, AppError> {
        let name = validate_name(name)?;
        self.ensure_unique_name(&name, Some(id))?;
        let mut next = self.index.clone();
        let profile = next
            .profiles
            .iter_mut()
            .find(|profile| profile.id == id)
            .ok_or(AppError::ProfileNotFound)?;
        profile.name = name;
        profile.updated_at = now;
        let updated = profile.clone();
        self.save_index(&next)?;
        self.index = next;
        Ok(updated)
    }

    pub(crate) fn update_subscription(
        &mut self,
        id: ProfileId,
        source_url: Option<&str>,
        user_agent: &str,
        update_interval_minutes: u32,
        now: DateTime<Utc>,
    ) -> Result<ProfileRecord, AppError> {
        validate_update_interval(update_interval_minutes)?;
        let masked = source_url.map(mask_url).transpose()?;
        let current = self.get(id)?;
        if current.source_kind != ProfileSourceKind::Subscription {
            return Err(AppError::ProfileStorageInvalid);
        }

        let private_path = self.profile_dir(id).join("private.json");
        let previous_private = source_url.map(|_| fs::read(&private_path)).transpose()?;
        if let Some(source_url) = source_url {
            let private = PrivateProfileRecord::subscription(source_url.to_string());
            let private_bytes =
                serde_json::to_vec_pretty(&private).map_err(|_| AppError::ProfileStorageInvalid)?;
            atomic_write(&private_path, &private_bytes)?;
            if let Err(error) = restrict_sensitive_file(&private_path) {
                if let Some(previous_private) = &previous_private {
                    let _ = atomic_write(&private_path, previous_private);
                }
                return Err(error);
            }
        }

        let mut next = self.index.clone();
        let profile = next
            .profiles
            .iter_mut()
            .find(|profile| profile.id == id)
            .ok_or(AppError::ProfileNotFound)?;
        if let Some(masked) = masked {
            profile.masked_source_url = Some(masked);
        }
        profile.subscription_user_agent = Some(user_agent.to_string());
        profile.update_interval_minutes = Some(update_interval_minutes);
        profile.next_update_at = Some(now);
        profile.consecutive_failures = 0;
        profile.last_error = None;
        profile.last_error_detail = None;
        profile.update_paused_reason = None;
        profile.updated_at = now;
        let updated = profile.clone();
        if let Err(error) = self.save_index(&next) {
            if let Some(previous_private) = &previous_private {
                let _ = atomic_write(&private_path, previous_private);
            }
            return Err(error);
        }
        self.index = next;
        Ok(updated)
    }

    pub(crate) fn subscription_url(&self, id: ProfileId) -> Result<String, AppError> {
        let profile = self
            .index
            .profiles
            .iter()
            .find(|profile| profile.id == id)
            .ok_or(AppError::ProfileNotFound)?;
        if profile.source_kind != ProfileSourceKind::Subscription {
            return Err(AppError::ProfileStorageInvalid);
        }
        let bytes = fs::read(self.profile_dir(id).join("private.json"))?;
        let private: PrivateProfileRecord =
            serde_json::from_slice(&bytes).map_err(|_| AppError::ProfileStorageInvalid)?;
        if !matches!(private.schema_version, 1 | PROFILE_SCHEMA_VERSION) {
            return Err(AppError::UnsupportedProfileSchema);
        }
        Ok(private.source_url)
    }

    // 候选源文件不参与核心启动；写入成功后再提交响应头元数据，失败不会影响现有配置。
    pub(crate) fn stage_subscription_source(
        &mut self,
        id: ProfileId,
        bytes: &[u8],
        usage: SubscriptionUsage,
        suggested_update_minutes: Option<u32>,
        now: DateTime<Utc>,
    ) -> Result<ProfileRecord, AppError> {
        let current = self
            .index
            .profiles
            .iter()
            .find(|profile| profile.id == id)
            .ok_or(AppError::ProfileNotFound)?;
        if current.source_kind != ProfileSourceKind::Subscription {
            return Err(AppError::ProfileStorageInvalid);
        }
        let profile_dir = self.profile_dir(id);
        atomic_write(&profile_dir.join("source.candidate.yaml"), bytes)?;

        let mut next = self.index.clone();
        let profile = next
            .profiles
            .iter_mut()
            .find(|profile| profile.id == id)
            .ok_or(AppError::ProfileNotFound)?;
        profile.subscription_usage = usage;
        profile.suggested_update_interval_minutes = suggested_update_minutes;
        profile.updated_at = now;
        let updated = profile.clone();
        self.save_index(&next)?;
        self.index = next;
        Ok(updated)
    }

    // 本地文件内容读取完成后才创建 Profile，源路径不会进入模型或持久化文件。
    pub(crate) fn create_local_source(
        &mut self,
        name: &str,
        bytes: &[u8],
        now: DateTime<Utc>,
    ) -> Result<ProfileRecord, AppError> {
        let name = validate_name(name)?;
        self.ensure_unique_name(&name, None)?;
        let profile = ProfileRecord::local(name, now);
        let profile_dir = self.profile_dir(profile.id);
        fs::create_dir(&profile_dir)?;

        let result = (|| {
            atomic_write(&profile_dir.join("source.candidate.yaml"), bytes)?;
            let mut next = self.index.clone();
            next.profiles.push(profile.clone());
            self.save_index(&next)?;
            self.index = next;
            Ok(profile.clone())
        })();
        if result.is_err() {
            let _ = fs::remove_dir_all(profile_dir);
        }
        result
    }

    // 索引是提交点。事务日志记录目标版本，启动恢复时据此判断清理已提交事务还是回滚半成品。
    pub(crate) fn commit_validated_config(
        &mut self,
        id: ProfileId,
        hash: String,
        now: DateTime<Utc>,
    ) -> Result<ProfileRecord, AppError> {
        let current = self
            .index
            .profiles
            .iter()
            .find(|profile| profile.id == id)
            .ok_or(AppError::ProfileNotFound)?;
        let target_version = current
            .config_version
            .checked_add(1)
            .ok_or(AppError::ProfileStorageInvalid)?;
        let profile_dir = self.profile_dir(id);
        let source_candidate = profile_dir.join("source.candidate.yaml");
        let generated_candidate = profile_dir.join("generated.candidate.yaml");
        if !source_candidate.is_file() || !generated_candidate.is_file() {
            return Err(AppError::ProfileStorageInvalid);
        }
        let is_composite = current.source_kind == ProfileSourceKind::Composite;
        let composite_candidate = profile_dir.join("composite.candidate.json");
        let next_definition = if is_composite {
            let bytes =
                fs::read(&composite_candidate).map_err(|_| AppError::CompositeGenerationFailed)?;
            let definition: CompositeDefinition =
                serde_json::from_slice(&bytes).map_err(|_| AppError::CompositeInvalid)?;
            crate::profile::composite::validate_definition(&definition, id)?;
            Some(definition)
        } else {
            None
        };
        let previous_definition = if is_composite && profile_dir.join("composite.json").is_file() {
            Some(self.composite_definition(id)?)
        } else {
            None
        };

        let journal_path = profile_dir.join("config.commit.json");
        let mut journal = ConfigCommitJournal {
            target_version,
            target_hash: hash.clone(),
            phase: ConfigCommitPhase::Prepared,
        };
        write_commit_journal(&journal_path, &journal)?;

        let result = (|| {
            backup_config_file(&profile_dir.join("source.yaml"))?;
            backup_config_file(&profile_dir.join("generated.yaml"))?;
            backup_config_file(&profile_dir.join("previous.yaml"))?;
            if is_composite {
                backup_config_file(&profile_dir.join("composite.json"))?;
                let backup = commit_backup_path(&profile_dir.join("composite.json"))?;
                if backup.is_file() {
                    fs::copy(backup, profile_dir.join("previous-composite.json"))?;
                }
            }
            journal.phase = ConfigCommitPhase::BackedUp;
            write_commit_journal(&journal_path, &journal)?;

            fs::rename(&source_candidate, profile_dir.join("source.yaml"))?;
            let generated_backup = commit_backup_path(&profile_dir.join("generated.yaml"))?;
            if generated_backup.is_file() {
                fs::copy(&generated_backup, profile_dir.join("previous.yaml"))?;
            }
            fs::rename(&generated_candidate, profile_dir.join("generated.yaml"))?;
            if is_composite {
                fs::rename(&composite_candidate, profile_dir.join("composite.json"))?;
            }

            let mut next = self.index.clone();
            if let Some(previous) = &previous_definition {
                update_reference_counts(&mut next, previous, false)?;
            }
            if let Some(definition) = &next_definition {
                update_reference_counts(&mut next, definition, true)?;
            }
            let profile = next
                .profiles
                .iter_mut()
                .find(|profile| profile.id == id)
                .ok_or(AppError::ProfileNotFound)?;
            profile.status = crate::profile::model::ProfileStatus::Ready;
            profile.updated_at = now;
            profile.last_success_at = Some(now);
            profile.consecutive_failures = 0;
            profile.last_error = None;
            profile.last_error_detail = None;
            profile.update_paused_reason = None;
            profile.next_update_at = profile
                .update_interval_minutes
                .map(|minutes| now + chrono::Duration::minutes(i64::from(minutes)));
            profile.config_version = target_version;
            profile.config_hash = Some(hash);
            if let Some(definition) = &next_definition {
                profile.composite_member_count = u16::try_from(definition.members.len())
                    .map_err(|_| AppError::CompositeInvalid)?;
            }
            let updated = profile.clone();
            self.save_index(&next)?;
            self.index = next;
            Ok(updated)
        })();

        if let Err(error) = result {
            let _ = rollback_config_commit(&profile_dir, &journal);
            return Err(error);
        }
        let _ = finalize_config_commit(&profile_dir);
        self.index
            .profiles
            .iter()
            .find(|profile| profile.id == id)
            .cloned()
            .ok_or(AppError::ProfileNotFound)
    }

    pub(crate) fn due_subscription_ids(&self, now: DateTime<Utc>) -> Vec<ProfileId> {
        let mut due: Vec<_> = self
            .index
            .profiles
            .iter()
            .filter(|profile| {
                profile.source_kind == ProfileSourceKind::Subscription
                    && profile.update_paused_reason.is_none()
                    && profile.next_update_at.is_some_and(|due_at| due_at <= now)
            })
            .collect();
        due.sort_by_key(|profile| (profile.next_update_at, profile.created_at));
        due.into_iter().map(|profile| profile.id).collect()
    }

    pub(crate) fn restore_previous_composite(
        &mut self,
        id: ProfileId,
        now: DateTime<Utc>,
    ) -> Result<ProfileRecord, AppError> {
        let profile = self.get(id)?;
        if profile.source_kind != ProfileSourceKind::Composite || profile.config_version < 2 {
            return Err(AppError::ProfileRollbackFailed);
        }
        let profile_dir = self.profile_dir(id);
        let previous_generated = profile_dir.join("previous.yaml");
        let previous_definition_path = profile_dir.join("previous-composite.json");
        if !previous_generated.is_file() || !previous_definition_path.is_file() {
            return Err(AppError::ProfileRollbackFailed);
        }
        let current_definition = self.composite_definition(id)?;
        let previous_definition: CompositeDefinition =
            serde_json::from_slice(&fs::read(&previous_definition_path)?)
                .map_err(|_| AppError::ProfileRollbackFailed)?;
        crate::profile::composite::validate_definition(&previous_definition, id)
            .map_err(|_| AppError::ProfileRollbackFailed)?;
        let generated = fs::read(&previous_generated)?;
        atomic_write(&profile_dir.join("generated.yaml"), &generated)?;
        atomic_write(&profile_dir.join("source.yaml"), &generated)?;
        atomic_write(
            &profile_dir.join("composite.json"),
            &fs::read(previous_definition_path)?,
        )?;

        let mut next = self.index.clone();
        update_reference_counts(&mut next, &current_definition, false)
            .map_err(|_| AppError::ProfileRollbackFailed)?;
        update_reference_counts(&mut next, &previous_definition, true)
            .map_err(|_| AppError::ProfileRollbackFailed)?;
        let record = next
            .profiles
            .iter_mut()
            .find(|record| record.id == id)
            .ok_or(AppError::ProfileRollbackFailed)?;
        record.config_version -= 1;
        record.config_hash = Some(sha256_hex(&generated));
        record.composite_member_count = u16::try_from(previous_definition.members.len())
            .map_err(|_| AppError::ProfileRollbackFailed)?;
        record.status = ProfileStatus::Ready;
        record.last_error = None;
        record.updated_at = now;
        let restored = record.clone();
        self.save_index(&next)
            .map_err(|_| AppError::ProfileRollbackFailed)?;
        self.index = next;
        Ok(restored)
    }

    pub(crate) fn record_update_failure(
        &mut self,
        id: ProfileId,
        now: DateTime<Utc>,
        code: &str,
        detail: Option<&str>,
        retry_at: Option<DateTime<Utc>>,
    ) -> Result<ProfileRecord, AppError> {
        let mut next = self.index.clone();
        let profile = next
            .profiles
            .iter_mut()
            .find(|profile| profile.id == id)
            .ok_or(AppError::ProfileNotFound)?;
        profile.consecutive_failures = profile.consecutive_failures.saturating_add(1);
        profile.updated_at = now;
        profile.last_error = Some(code.to_string());
        profile.last_error_detail = detail.map(str::to_string);
        profile.next_update_at = retry_at;
        profile.update_paused_reason = retry_at.is_none().then(|| code.to_string());
        profile.status = if retry_at.is_some() {
            crate::profile::model::ProfileStatus::Failed
        } else {
            crate::profile::model::ProfileStatus::Disabled
        };
        let updated = profile.clone();
        self.save_index(&next)?;
        self.index = next;
        Ok(updated)
    }

    // 目录先改名为同根临时目录，索引提交失败时可以无损恢复，且 UUID 路径不会越出仓储根目录。
    pub(crate) fn delete(&mut self, id: ProfileId) -> Result<(), AppError> {
        if self.index.active_profile_id == Some(id) {
            return Err(AppError::ActiveProfileDelete);
        }
        let deleting = self.get(id)?;
        if deleting.referenced_by_count > 0 {
            return Err(AppError::CompositeMemberReferenced);
        }
        let composite_definition = (deleting.source_kind == ProfileSourceKind::Composite)
            .then(|| self.composite_definition(id))
            .transpose()?;

        let profile_dir = self.profile_dir(id);
        let deleting_dir = self.root.join(format!("{id}.deleting"));
        if deleting_dir.exists() {
            fs::remove_dir_all(&deleting_dir)?;
        }
        fs::rename(&profile_dir, &deleting_dir)?;

        let mut next = self.index.clone();
        if let Some(definition) = &composite_definition {
            update_reference_counts(&mut next, definition, false)?;
        }
        next.profiles.retain(|profile| profile.id != id);
        if let Err(error) = self.save_index(&next) {
            let _ = fs::rename(&deleting_dir, &profile_dir);
            return Err(error);
        }

        self.index = next;
        let _ = fs::remove_dir_all(deleting_dir);
        Ok(())
    }

    fn profile_dir(&self, id: ProfileId) -> PathBuf {
        self.root.join(id.to_string())
    }

    fn save_index(&self, index: &ProfileIndex) -> Result<(), AppError> {
        let bytes =
            serde_json::to_vec_pretty(index).map_err(|_| AppError::ProfileStorageInvalid)?;
        atomic_write(&self.index_path, &bytes)
    }

    fn ensure_unique_name(
        &self,
        name: &str,
        excluded_id: Option<ProfileId>,
    ) -> Result<(), AppError> {
        let normalized = name.to_lowercase();
        let duplicate = self.index.profiles.iter().any(|profile| {
            Some(profile.id) != excluded_id && profile.name.to_lowercase() == normalized
        });
        if duplicate {
            Err(AppError::ProfileNameConflict)
        } else {
            Ok(())
        }
    }

    fn ensure_profile_exists(&self, id: ProfileId) -> Result<(), AppError> {
        self.index
            .profiles
            .iter()
            .any(|profile| profile.id == id)
            .then_some(())
            .ok_or(AppError::ProfileNotFound)
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum ConfigCommitPhase {
    Prepared,
    BackedUp,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct ConfigCommitJournal {
    target_version: u64,
    target_hash: String,
    phase: ConfigCommitPhase,
}

fn write_commit_journal(path: &Path, journal: &ConfigCommitJournal) -> Result<(), AppError> {
    let bytes = serde_json::to_vec_pretty(journal).map_err(|_| AppError::ProfileStorageInvalid)?;
    atomic_write(path, &bytes)
}

fn backup_config_file(path: &Path) -> Result<(), AppError> {
    if path.exists() {
        let backup = commit_backup_path(path)?;
        if backup.exists() {
            return Err(AppError::ProfileStorageInvalid);
        }
        fs::rename(path, backup)?;
    }
    Ok(())
}

fn commit_backup_path(path: &Path) -> Result<PathBuf, AppError> {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| AppError::PathUnavailable(path.display().to_string()))?;
    Ok(path.with_file_name(format!("{name}.commit-backup")))
}

// 回滚先把新文件放回候选区，再恢复三份旧文件；这样验证成功但提交失败的候选仍可重试。
fn rollback_config_commit(
    profile_dir: &Path,
    journal: &ConfigCommitJournal,
) -> Result<(), AppError> {
    if matches!(journal.phase, ConfigCommitPhase::BackedUp) {
        return rollback_backed_up_commit(profile_dir);
    }
    for name in [
        "source.yaml",
        "generated.yaml",
        "previous.yaml",
        "composite.json",
    ] {
        restore_commit_backup(&profile_dir.join(name))?;
    }
    remove_commit_journal(profile_dir)
}

fn rollback_backed_up_commit(profile_dir: &Path) -> Result<(), AppError> {
    for (target, candidate) in [
        ("source.yaml", "source.candidate.yaml"),
        ("generated.yaml", "generated.candidate.yaml"),
        ("composite.json", "composite.candidate.json"),
    ] {
        let target = profile_dir.join(target);
        let candidate = profile_dir.join(candidate);
        if !candidate.exists() && target.exists() {
            fs::rename(target, candidate)?;
        }
    }
    for name in ["source.yaml", "generated.yaml", "composite.json"] {
        restore_commit_backup(&profile_dir.join(name))?;
    }
    let previous = profile_dir.join("previous.yaml");
    let previous_backup = commit_backup_path(&previous)?;
    if previous_backup.exists() {
        if previous.exists() {
            fs::remove_file(&previous)?;
        }
        fs::rename(previous_backup, previous)?;
    } else if previous.exists() {
        fs::remove_file(previous)?;
    }
    remove_commit_journal(profile_dir)
}

fn restore_commit_backup(path: &Path) -> Result<(), AppError> {
    let backup = commit_backup_path(path)?;
    if backup.exists() {
        if path.exists() {
            fs::remove_file(path)?;
        }
        fs::rename(backup, path)?;
    }
    Ok(())
}

fn finalize_config_commit(profile_dir: &Path) -> Result<(), AppError> {
    for name in [
        "source.yaml",
        "generated.yaml",
        "previous.yaml",
        "composite.json",
    ] {
        let backup = commit_backup_path(&profile_dir.join(name))?;
        if backup.exists() {
            fs::remove_file(backup)?;
        }
    }
    remove_commit_journal(profile_dir)
}

fn remove_commit_journal(profile_dir: &Path) -> Result<(), AppError> {
    let journal = profile_dir.join("config.commit.json");
    if journal.exists() {
        fs::remove_file(journal)?;
    }
    Ok(())
}

fn validate_index(index: &ProfileIndex) -> Result<(), AppError> {
    if index.schema_version != PROFILE_SCHEMA_VERSION {
        return Err(AppError::UnsupportedProfileSchema);
    }
    let mut ids = HashSet::with_capacity(index.profiles.len());
    if index.profiles.iter().any(|profile| !ids.insert(profile.id)) {
        return Err(AppError::ProfileIndexCorrupt);
    }
    if index
        .active_profile_id
        .is_some_and(|active| !ids.contains(&active))
    {
        return Err(AppError::ProfileIndexCorrupt);
    }
    Ok(())
}

fn update_reference_counts(
    index: &mut ProfileIndex,
    definition: &CompositeDefinition,
    increment: bool,
) -> Result<(), AppError> {
    for member in &definition.members {
        let profile = index
            .profiles
            .iter_mut()
            .find(|profile| profile.id == member.profile_id)
            .ok_or(AppError::CompositeMemberMissing)?;
        profile.referenced_by_count = if increment {
            profile
                .referenced_by_count
                .checked_add(1)
                .ok_or(AppError::ProfileStorageInvalid)?
        } else {
            profile
                .referenced_by_count
                .checked_sub(1)
                .ok_or(AppError::ProfileStorageInvalid)?
        };
    }
    Ok(())
}

fn validate_name(name: &str) -> Result<String, AppError> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 80 || name.chars().any(char::is_control) {
        return Err(AppError::InvalidProfileName);
    }
    Ok(name.to_string())
}

fn validate_update_interval(value: u32) -> Result<(), AppError> {
    if (15..=10_080).contains(&value) {
        Ok(())
    } else {
        Err(AppError::InvalidUpdateInterval)
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn has_profile_directories(root: &Path) -> Result<bool, AppError> {
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        let raw_id = name.strip_suffix(".deleting").unwrap_or(name);
        if ProfileId::from_str(raw_id).is_ok() {
            return Ok(true);
        }
    }
    Ok(false)
}

// 索引是目录事务的提交点：索引仍包含 Profile 时恢复删除临时目录，索引已移除时完成清理。
fn recover_profile_directories(root: &Path, index: &ProfileIndex) -> Result<(), AppError> {
    let ids = index
        .profiles
        .iter()
        .map(|profile| profile.id)
        .collect::<HashSet<_>>();

    for entry in fs::read_dir(root)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };

        if let Some(raw_id) = name.strip_suffix(".deleting") {
            let Ok(id) = ProfileId::from_str(raw_id) else {
                continue;
            };
            let profile_dir = root.join(id.to_string());
            if ids.contains(&id) && !profile_dir.exists() {
                fs::rename(entry.path(), profile_dir)?;
            } else {
                fs::remove_dir_all(entry.path())?;
            }
            continue;
        }

        if let Ok(id) = ProfileId::from_str(name) {
            if !ids.contains(&id) {
                fs::remove_dir_all(entry.path())?;
            }
        }
    }
    Ok(())
}

fn recover_config_commits(root: &Path, index: &ProfileIndex) -> Result<(), AppError> {
    for profile in &index.profiles {
        let profile_dir = root.join(profile.id.to_string());
        let journal_path = profile_dir.join("config.commit.json");
        recover_interrupted_write(&journal_path)?;
        if !journal_path.exists() {
            continue;
        }
        let bytes = fs::read(&journal_path)?;
        let journal: ConfigCommitJournal =
            serde_json::from_slice(&bytes).map_err(|_| AppError::ProfileStorageInvalid)?;
        let committed = profile.config_version == journal.target_version
            && profile.config_hash.as_deref() == Some(journal.target_hash.as_str());
        if committed {
            finalize_config_commit(&profile_dir)?;
        } else {
            rollback_config_commit(&profile_dir, &journal)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::ProfileRepository;
    use crate::{
        error::AppError,
        profile::model::{CompositeMember, SubscriptionUsage},
    };
    use chrono::{TimeZone, Utc};
    use std::fs;
    use tempfile::tempdir;

    fn ready_local(
        repository: &mut ProfileRepository,
        name: &str,
        now: chrono::DateTime<Utc>,
    ) -> crate::profile::ProfileRecord {
        let profile = repository
            .create_local_source(name, b"proxies: []", now)
            .unwrap();
        repository
            .stage_generated_config(profile.id, b"proxies: []")
            .unwrap();
        repository
            .commit_validated_config(profile.id, format!("hash-{name}"), now)
            .unwrap()
    }

    #[test]
    fn migrates_v1_index_without_changing_active_profile_or_records() {
        let root = tempdir().unwrap();
        let now = Utc.with_ymd_and_hms(2026, 8, 10, 1, 0, 0).unwrap();
        let mut repository = ProfileRepository::load(root.path().to_path_buf()).unwrap();
        let profile = ready_local(&mut repository, "Legacy", now);
        repository.set_active_profile(profile.id).unwrap();
        drop(repository);

        let index_path = root.path().join("index.json");
        let mut index: serde_json::Value =
            serde_json::from_slice(&fs::read(&index_path).unwrap()).unwrap();
        index["schema_version"] = serde_json::json!(1);
        index["profiles"][0]
            .as_object_mut()
            .unwrap()
            .remove("composite_member_count");
        index["profiles"][0]
            .as_object_mut()
            .unwrap()
            .remove("referenced_by_count");
        fs::write(&index_path, serde_json::to_vec_pretty(&index).unwrap()).unwrap();

        let migrated = ProfileRepository::load(root.path().to_path_buf()).unwrap();
        assert_eq!(migrated.active_profile_id(), Some(profile.id));
        assert_eq!(migrated.get(profile.id).unwrap().name, "Legacy");
        let persisted: serde_json::Value =
            serde_json::from_slice(&fs::read(index_path).unwrap()).unwrap();
        assert_eq!(persisted["schema_version"], 2);
    }

    #[test]
    fn composite_references_block_member_deletion_and_release_on_delete() {
        let root = tempdir().unwrap();
        let now = Utc.with_ymd_and_hms(2026, 8, 10, 1, 0, 0).unwrap();
        let mut repository = ProfileRepository::load(root.path().to_path_buf()).unwrap();
        let first = ready_local(&mut repository, "First", now);
        let second = ready_local(&mut repository, "Second", now);
        let members = vec![
            CompositeMember {
                profile_id: first.id,
                alias: "One".into(),
                enabled: true,
                order: 0,
            },
            CompositeMember {
                profile_id: second.id,
                alias: "Two".into(),
                enabled: true,
                order: 1,
            },
        ];
        let (composite, _) = repository
            .create_composite("Combined", members, now)
            .unwrap();
        repository
            .stage_composite_source(composite.id, b"proxies: []")
            .unwrap();
        repository
            .stage_generated_config(composite.id, b"proxies: []")
            .unwrap();
        repository
            .commit_validated_config(composite.id, "hash-composite".into(), now)
            .unwrap();

        assert!(matches!(
            repository.delete(first.id),
            Err(AppError::CompositeMemberReferenced)
        ));
        repository.delete(composite.id).unwrap();
        assert_eq!(repository.get(first.id).unwrap().referenced_by_count, 0);
        repository.delete(first.id).unwrap();
    }

    #[test]
    fn restores_previous_composite_definition_and_member_references() {
        let root = tempdir().unwrap();
        let now = Utc.with_ymd_and_hms(2026, 8, 10, 1, 0, 0).unwrap();
        let mut repository = ProfileRepository::load(root.path().to_path_buf()).unwrap();
        let first = ready_local(&mut repository, "First", now);
        let second = ready_local(&mut repository, "Second", now);
        let third = ready_local(&mut repository, "Third", now);
        let member = |profile_id, alias: &str, order| CompositeMember {
            profile_id,
            alias: alias.into(),
            enabled: true,
            order,
        };
        let (composite, _) = repository
            .create_composite(
                "Combined",
                vec![member(first.id, "One", 0), member(second.id, "Two", 1)],
                now,
            )
            .unwrap();
        repository
            .stage_composite_source(composite.id, b"proxies: [old]")
            .unwrap();
        repository
            .stage_generated_config(composite.id, b"proxies: [old]")
            .unwrap();
        repository
            .commit_validated_config(composite.id, "old-hash".into(), now)
            .unwrap();
        repository
            .update_composite_definition(
                composite.id,
                vec![member(first.id, "One", 0), member(third.id, "Three", 1)],
            )
            .unwrap();
        repository
            .stage_composite_source(composite.id, b"proxies: [new]")
            .unwrap();
        repository
            .stage_generated_config(composite.id, b"proxies: [new]")
            .unwrap();
        repository
            .commit_validated_config(composite.id, "new-hash".into(), now)
            .unwrap();

        repository
            .restore_previous_composite(composite.id, now)
            .unwrap();

        let definition = repository.composite_definition(composite.id).unwrap();
        assert_eq!(definition.members[1].profile_id, second.id);
        assert_eq!(repository.get(second.id).unwrap().referenced_by_count, 1);
        assert_eq!(repository.get(third.id).unwrap().referenced_by_count, 0);
        assert_eq!(
            repository.read_generated_config(composite.id).unwrap(),
            b"proxies: [old]"
        );
    }

    #[test]
    fn creates_subscription_without_leaking_url_into_the_index() {
        let root = tempdir().unwrap();
        let mut repository = ProfileRepository::load(root.path().to_path_buf()).unwrap();
        let now = Utc.with_ymd_and_hms(2026, 6, 14, 1, 0, 0).unwrap();

        let profile = repository
            .create_subscription(
                "Primary",
                "https://example.com/sub?token=private-token",
                "mihomo",
                60,
                now,
            )
            .unwrap();

        let index = fs::read_to_string(root.path().join("index.json")).unwrap();
        let private = fs::read_to_string(
            root.path()
                .join(profile.id.to_string())
                .join("private.json"),
        )
        .unwrap();
        assert!(!index.contains("private-token"));
        assert!(private.contains("private-token"));
        assert_eq!(
            profile.masked_source_url.as_deref(),
            Some("https://example.com/…")
        );
    }

    #[test]
    fn updates_subscription_private_data_without_leaking_it() {
        let root = tempdir().unwrap();
        let mut repository = ProfileRepository::load(root.path().to_path_buf()).unwrap();
        let now = Utc.with_ymd_and_hms(2026, 6, 14, 1, 0, 0).unwrap();
        let profile = repository
            .create_subscription("Primary", "https://example.com/old", "mihomo", 60, now)
            .unwrap();

        let updated = repository
            .update_subscription(
                profile.id,
                Some("https://new.example.com/sub?token=new-private-token"),
                "custom-agent",
                120,
                now,
            )
            .unwrap();

        let index = fs::read_to_string(root.path().join("index.json")).unwrap();
        assert!(!index.contains("new-private-token"));
        assert_eq!(updated.update_interval_minutes, Some(120));
        assert_eq!(
            updated.subscription_user_agent.as_deref(),
            Some("custom-agent")
        );
        assert_eq!(
            repository.subscription_url(profile.id).unwrap(),
            "https://new.example.com/sub?token=new-private-token"
        );

        let agent_only = repository
            .update_subscription(profile.id, None, "mihomo", 180, now)
            .unwrap();
        assert_eq!(
            repository.subscription_url(profile.id).unwrap(),
            "https://new.example.com/sub?token=new-private-token"
        );
        assert_eq!(
            agent_only.subscription_user_agent.as_deref(),
            Some("mihomo")
        );
    }

    #[test]
    fn persists_due_retry_and_paused_update_state() {
        let root = tempdir().unwrap();
        let mut repository = ProfileRepository::load(root.path().to_path_buf()).unwrap();
        let now = Utc.with_ymd_and_hms(2026, 7, 15, 1, 0, 0).unwrap();
        let profile = repository
            .create_subscription("Scheduled", "https://example.com/sub", "mihomo", 60, now)
            .unwrap();
        assert_eq!(repository.due_subscription_ids(now), vec![profile.id]);

        let retry_at = now + chrono::Duration::minutes(5);
        repository
            .record_update_failure(
                profile.id,
                now,
                "subscription_temporary",
                None,
                Some(retry_at),
            )
            .unwrap();
        let reloaded = ProfileRepository::load(root.path().to_path_buf()).unwrap();
        assert!(reloaded.due_subscription_ids(now).is_empty());
        assert_eq!(reloaded.due_subscription_ids(retry_at), vec![profile.id]);

        repository
            .record_update_failure(profile.id, now, "subscription_authentication", None, None)
            .unwrap();
        assert!(repository.due_subscription_ids(retry_at).is_empty());
        let paused = repository.get(profile.id).unwrap();
        assert_eq!(
            paused.update_paused_reason.as_deref(),
            Some("subscription_authentication")
        );

        let resumed = repository
            .update_subscription(
                profile.id,
                Some("https://example.com/new"),
                "mihomo",
                120,
                now,
            )
            .unwrap();
        assert!(resumed.update_paused_reason.is_none());
        assert_eq!(repository.due_subscription_ids(now), vec![profile.id]);
    }

    #[test]
    fn repeated_profile_lifecycle_remains_consistent() {
        let root = tempdir().unwrap();
        let mut repository = ProfileRepository::load(root.path().to_path_buf()).unwrap();
        let now = Utc.with_ymd_and_hms(2026, 7, 15, 2, 0, 0).unwrap();
        let mut previous = None;

        for index in 0..50 {
            let profile = repository
                .create_local_source(&format!("Profile {index}"), b"rules: [MATCH,DIRECT]", now)
                .unwrap();
            repository
                .stage_generated_config(profile.id, b"rules: [MATCH,DIRECT]")
                .unwrap();
            repository
                .commit_validated_config(profile.id, format!("hash-{index}"), now)
                .unwrap();
            repository.set_active_profile(profile.id).unwrap();
            if let Some(old) = previous.replace(profile.id) {
                repository.delete(old).unwrap();
            }
        }

        let reloaded = ProfileRepository::load(root.path().to_path_buf()).unwrap();
        assert_eq!(reloaded.list().len(), 1);
        assert_eq!(reloaded.active_profile_id(), previous);
    }

    #[test]
    fn corrupted_private_and_missing_generated_files_fail_closed() {
        let root = tempdir().unwrap();
        let mut repository = ProfileRepository::load(root.path().to_path_buf()).unwrap();
        let now = Utc.with_ymd_and_hms(2026, 7, 15, 2, 0, 0).unwrap();
        let subscription = repository
            .create_subscription("Private", "https://example.com/sub", "mihomo", 60, now)
            .unwrap();
        fs::write(
            root.path()
                .join(subscription.id.to_string())
                .join("private.json"),
            "{broken",
        )
        .unwrap();
        assert!(repository.subscription_url(subscription.id).is_err());

        let local = repository
            .create_local_source("Generated", b"rules: [MATCH,DIRECT]", now)
            .unwrap();
        repository
            .stage_generated_config(local.id, b"rules: [MATCH,DIRECT]")
            .unwrap();
        repository
            .commit_validated_config(local.id, "hash".to_string(), now)
            .unwrap();
        fs::remove_file(
            root.path()
                .join(local.id.to_string())
                .join("generated.yaml"),
        )
        .unwrap();
        assert!(matches!(
            repository.generated_config_path(local.id),
            Err(AppError::ProfileRequired)
        ));
    }

    #[test]
    fn persists_rename_and_delete_operations() {
        let root = tempdir().unwrap();
        let mut repository = ProfileRepository::load(root.path().to_path_buf()).unwrap();
        let now = Utc.with_ymd_and_hms(2026, 6, 14, 1, 0, 0).unwrap();
        let profile = repository
            .create_subscription("Old", "https://example.com/sub", "mihomo", 60, now)
            .unwrap();

        let renamed = repository.rename(profile.id, "New", now).unwrap();
        assert_eq!(renamed.name, "New");
        repository.delete(profile.id).unwrap();

        let reloaded = ProfileRepository::load(root.path().to_path_buf()).unwrap();
        assert!(reloaded.list().is_empty());
        assert!(!root.path().join(profile.id.to_string()).exists());
    }

    #[test]
    fn backs_up_a_corrupt_index_and_returns_an_error() {
        let root = tempdir().unwrap();
        fs::write(root.path().join("index.json"), "{broken").unwrap();

        assert!(ProfileRepository::load(root.path().to_path_buf()).is_err());
        assert!(root.path().join("index.json.corrupt").is_file());
    }

    #[test]
    fn rejects_duplicate_names_and_invalid_intervals() {
        let root = tempdir().unwrap();
        let mut repository = ProfileRepository::load(root.path().to_path_buf()).unwrap();
        let now = Utc.with_ymd_and_hms(2026, 6, 14, 1, 0, 0).unwrap();
        repository
            .create_subscription("Primary", "https://example.com/one", "mihomo", 60, now)
            .unwrap();

        assert!(repository
            .create_subscription("primary", "https://example.com/two", "mihomo", 60, now)
            .is_err());
        repository
            .create_subscription("Ä", "https://example.com/three", "mihomo", 60, now)
            .unwrap();
        assert!(repository
            .create_subscription("ä", "https://example.com/four", "mihomo", 60, now)
            .is_err());
        assert!(repository
            .create_subscription("Other", "https://example.com/two", "mihomo", 1, now)
            .is_err());
    }

    #[test]
    fn refuses_to_delete_the_active_profile() {
        let root = tempdir().unwrap();
        let mut repository = ProfileRepository::load(root.path().to_path_buf()).unwrap();
        let now = Utc.with_ymd_and_hms(2026, 6, 14, 1, 0, 0).unwrap();
        let profile = repository
            .create_subscription("Primary", "https://example.com/sub", "mihomo", 60, now)
            .unwrap();
        repository.index.active_profile_id = Some(profile.id);
        repository.save_index(&repository.index).unwrap();

        assert!(repository.delete(profile.id).is_err());
        assert!(root.path().join(profile.id.to_string()).is_dir());
    }

    #[test]
    fn rejects_unknown_schema_without_overwriting_it() {
        let root = tempdir().unwrap();
        fs::write(
            root.path().join("index.json"),
            r#"{"schema_version":99,"active_profile_id":null,"profiles":[]}"#,
        )
        .unwrap();

        assert!(ProfileRepository::load(root.path().to_path_buf()).is_err());
        assert!(root.path().join("index.json").is_file());
        assert!(!root.path().join("index.json.corrupt").exists());
    }

    #[test]
    fn restores_a_delete_interrupted_before_index_commit() {
        let root = tempdir().unwrap();
        let mut repository = ProfileRepository::load(root.path().to_path_buf()).unwrap();
        let now = Utc.with_ymd_and_hms(2026, 6, 14, 1, 0, 0).unwrap();
        let profile = repository
            .create_subscription("Primary", "https://example.com/sub", "mihomo", 60, now)
            .unwrap();
        let profile_dir = root.path().join(profile.id.to_string());
        let deleting_dir = root.path().join(format!("{}.deleting", profile.id));
        fs::rename(&profile_dir, &deleting_dir).unwrap();

        let reloaded = ProfileRepository::load(root.path().to_path_buf()).unwrap();

        assert_eq!(reloaded.list().len(), 1);
        assert!(profile_dir.is_dir());
        assert!(!deleting_dir.exists());
    }

    #[test]
    fn removes_an_uncommitted_profile_directory() {
        let root = tempdir().unwrap();
        let repository = ProfileRepository::load(root.path().to_path_buf()).unwrap();
        let orphan = root
            .path()
            .join(crate::profile::model::ProfileId::new().to_string());
        fs::create_dir(&orphan).unwrap();
        fs::write(orphan.join("private.json"), "secret").unwrap();
        drop(repository);

        ProfileRepository::load(root.path().to_path_buf()).unwrap();

        assert!(!orphan.exists());
    }

    #[test]
    fn missing_index_does_not_delete_existing_profile_directories() {
        let root = tempdir().unwrap();
        let repository = ProfileRepository::load(root.path().to_path_buf()).unwrap();
        let orphan = root
            .path()
            .join(crate::profile::model::ProfileId::new().to_string());
        fs::create_dir(&orphan).unwrap();
        fs::write(orphan.join("private.json"), "secret").unwrap();
        fs::remove_file(root.path().join("index.json")).unwrap();
        drop(repository);

        assert!(ProfileRepository::load(root.path().to_path_buf()).is_err());
        assert!(orphan.is_dir());
        assert_eq!(
            fs::read_to_string(orphan.join("private.json")).unwrap(),
            "secret"
        );
    }

    #[test]
    fn stages_subscription_content_and_response_metadata() {
        let root = tempdir().unwrap();
        let mut repository = ProfileRepository::load(root.path().to_path_buf()).unwrap();
        let now = Utc.with_ymd_and_hms(2026, 6, 14, 1, 0, 0).unwrap();
        let profile = repository
            .create_subscription(
                "Primary",
                "https://example.com/sub?token=private",
                "mihomo",
                60,
                now,
            )
            .unwrap();
        let usage = SubscriptionUsage {
            upload: Some(1),
            download: Some(2),
            total: Some(3),
            expires_at: None,
            ..SubscriptionUsage::default()
        };

        let updated = repository
            .stage_subscription_source(profile.id, b"proxies: []", usage, Some(360), now)
            .unwrap();

        assert_eq!(updated.subscription_usage.total, Some(3));
        assert_eq!(updated.suggested_update_interval_minutes, Some(360));
        assert_eq!(
            fs::read(
                root.path()
                    .join(profile.id.to_string())
                    .join("source.candidate.yaml")
            )
            .unwrap(),
            b"proxies: []"
        );
        assert_eq!(
            repository.subscription_url(profile.id).unwrap(),
            "https://example.com/sub?token=private"
        );
    }

    #[test]
    fn creates_local_candidate_without_persisting_a_source_path() {
        let root = tempdir().unwrap();
        let mut repository = ProfileRepository::load(root.path().to_path_buf()).unwrap();
        let now = Utc.with_ymd_and_hms(2026, 6, 14, 1, 0, 0).unwrap();

        let profile = repository
            .create_local_source("Local", b"proxies: []", now)
            .unwrap();

        let index = fs::read_to_string(root.path().join("index.json")).unwrap();
        assert!(!index.contains(".yaml"));
        assert!(!root
            .path()
            .join(profile.id.to_string())
            .join("private.json")
            .exists());
        assert!(root
            .path()
            .join(profile.id.to_string())
            .join("source.candidate.yaml")
            .is_file());
    }

    #[test]
    fn subscription_staging_rejects_local_profiles_before_writing() {
        let root = tempdir().unwrap();
        let mut repository = ProfileRepository::load(root.path().to_path_buf()).unwrap();
        let now = Utc.with_ymd_and_hms(2026, 6, 14, 1, 0, 0).unwrap();
        let profile = repository
            .create_local_source("Local", b"original", now)
            .unwrap();
        let candidate = root
            .path()
            .join(profile.id.to_string())
            .join("source.candidate.yaml");

        assert!(repository
            .stage_subscription_source(
                profile.id,
                b"replacement",
                SubscriptionUsage::default(),
                None,
                now,
            )
            .is_err());
        assert_eq!(fs::read(candidate).unwrap(), b"original");
    }

    #[test]
    fn commits_validated_files_and_moves_the_current_config_to_previous() {
        let root = tempdir().unwrap();
        let mut repository = ProfileRepository::load(root.path().to_path_buf()).unwrap();
        let now = Utc.with_ymd_and_hms(2026, 6, 14, 1, 0, 0).unwrap();
        let profile = repository
            .create_local_source("Local", b"new-source", now)
            .unwrap();
        let profile_dir = root.path().join(profile.id.to_string());
        fs::write(profile_dir.join("source.yaml"), "old-source").unwrap();
        fs::write(profile_dir.join("generated.yaml"), "old-generated").unwrap();
        fs::write(profile_dir.join("previous.yaml"), "older-generated").unwrap();
        repository
            .stage_generated_config(profile.id, b"new-generated")
            .unwrap();

        let updated = repository
            .commit_validated_config(profile.id, "a".repeat(64), now)
            .unwrap();

        assert_eq!(updated.config_version, 1);
        assert_eq!(updated.config_hash, Some("a".repeat(64)));
        assert_eq!(
            fs::read(profile_dir.join("source.yaml")).unwrap(),
            b"new-source"
        );
        assert_eq!(
            fs::read(profile_dir.join("generated.yaml")).unwrap(),
            b"new-generated"
        );
        assert_eq!(
            fs::read(profile_dir.join("previous.yaml")).unwrap(),
            b"old-generated"
        );
        assert!(!profile_dir.join("config.commit.json").exists());
    }

    #[test]
    fn restores_all_files_when_index_commit_fails() {
        let root = tempdir().unwrap();
        let mut repository = ProfileRepository::load(root.path().to_path_buf()).unwrap();
        let now = Utc.with_ymd_and_hms(2026, 6, 14, 1, 0, 0).unwrap();
        let profile = repository
            .create_local_source("Local", b"new-source", now)
            .unwrap();
        let profile_dir = root.path().join(profile.id.to_string());
        fs::write(profile_dir.join("source.yaml"), "old-source").unwrap();
        fs::write(profile_dir.join("generated.yaml"), "old-generated").unwrap();
        fs::write(profile_dir.join("previous.yaml"), "older-generated").unwrap();
        repository
            .stage_generated_config(profile.id, b"new-generated")
            .unwrap();
        fs::create_dir(root.path().join("index.json.previous")).unwrap();

        assert!(repository
            .commit_validated_config(profile.id, "b".repeat(64), now)
            .is_err());

        assert_eq!(
            fs::read(profile_dir.join("source.yaml")).unwrap(),
            b"old-source"
        );
        assert_eq!(
            fs::read(profile_dir.join("generated.yaml")).unwrap(),
            b"old-generated"
        );
        assert_eq!(
            fs::read(profile_dir.join("previous.yaml")).unwrap(),
            b"older-generated"
        );
        assert_eq!(
            fs::read(profile_dir.join("source.candidate.yaml")).unwrap(),
            b"new-source"
        );
        assert_eq!(
            fs::read(profile_dir.join("generated.candidate.yaml")).unwrap(),
            b"new-generated"
        );
    }

    #[test]
    fn recovers_an_interrupted_uncommitted_config_transaction() {
        let root = tempdir().unwrap();
        let mut repository = ProfileRepository::load(root.path().to_path_buf()).unwrap();
        let now = Utc.with_ymd_and_hms(2026, 6, 14, 1, 0, 0).unwrap();
        let profile = repository
            .create_local_source("Local", b"new-source", now)
            .unwrap();
        let profile_dir = root.path().join(profile.id.to_string());
        fs::write(profile_dir.join("source.yaml.commit-backup"), "old-source").unwrap();
        fs::write(
            profile_dir.join("generated.yaml.commit-backup"),
            "old-generated",
        )
        .unwrap();
        fs::write(profile_dir.join("source.yaml"), "new-source").unwrap();
        fs::write(profile_dir.join("generated.yaml"), "new-generated").unwrap();
        fs::remove_file(profile_dir.join("source.candidate.yaml")).unwrap();
        fs::write(
            profile_dir.join("config.commit.json"),
            serde_json::to_vec(&super::ConfigCommitJournal {
                target_version: 1,
                target_hash: "c".repeat(64),
                phase: super::ConfigCommitPhase::BackedUp,
            })
            .unwrap(),
        )
        .unwrap();
        drop(repository);

        ProfileRepository::load(root.path().to_path_buf()).unwrap();

        assert_eq!(
            fs::read(profile_dir.join("source.yaml")).unwrap(),
            b"old-source"
        );
        assert_eq!(
            fs::read(profile_dir.join("generated.yaml")).unwrap(),
            b"old-generated"
        );
        assert_eq!(
            fs::read(profile_dir.join("source.candidate.yaml")).unwrap(),
            b"new-source"
        );
        assert_eq!(
            fs::read(profile_dir.join("generated.candidate.yaml")).unwrap(),
            b"new-generated"
        );
    }

    #[test]
    fn finalizes_cleanup_for_an_already_committed_transaction() {
        let root = tempdir().unwrap();
        let mut repository = ProfileRepository::load(root.path().to_path_buf()).unwrap();
        let now = Utc.with_ymd_and_hms(2026, 6, 14, 1, 0, 0).unwrap();
        let profile = repository
            .create_local_source("Local", b"new-source", now)
            .unwrap();
        let profile_dir = root.path().join(profile.id.to_string());
        repository
            .stage_generated_config(profile.id, b"new-generated")
            .unwrap();
        repository
            .commit_validated_config(profile.id, "d".repeat(64), now)
            .unwrap();
        fs::write(profile_dir.join("source.yaml.commit-backup"), "old-source").unwrap();
        fs::write(
            profile_dir.join("generated.yaml.commit-backup"),
            "old-generated",
        )
        .unwrap();
        fs::write(
            profile_dir.join("config.commit.json"),
            serde_json::to_vec(&super::ConfigCommitJournal {
                target_version: 1,
                target_hash: "d".repeat(64),
                phase: super::ConfigCommitPhase::BackedUp,
            })
            .unwrap(),
        )
        .unwrap();
        drop(repository);

        let loaded = ProfileRepository::load(root.path().to_path_buf()).unwrap();

        assert_eq!(loaded.list()[0].config_version, 1);
        assert_eq!(
            fs::read(profile_dir.join("source.yaml")).unwrap(),
            b"new-source"
        );
        assert_eq!(
            fs::read(profile_dir.join("generated.yaml")).unwrap(),
            b"new-generated"
        );
        assert!(!profile_dir.join("config.commit.json").exists());
        assert!(!profile_dir.join("source.yaml.commit-backup").exists());
        assert!(!profile_dir.join("generated.yaml.commit-backup").exists());
    }
}
