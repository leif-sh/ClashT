use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    str::FromStr,
};

use chrono::{DateTime, Utc};

use crate::{
    error::AppError,
    profile::{
        model::{
            PrivateProfileRecord, ProfileId, ProfileIndex, ProfileRecord, ProfileSourceKind,
            SubscriptionUsage, PROFILE_SCHEMA_VERSION,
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
        let index = match fs::read(&index_path) {
            Ok(bytes) => match serde_json::from_slice::<ProfileIndex>(&bytes) {
                Ok(index) => match validate_index(&index) {
                    Ok(()) => index,
                    Err(AppError::ProfileIndexCorrupt) => {
                        backup_corrupt_file(&index_path)?;
                        return Err(AppError::ProfileIndexCorrupt);
                    }
                    Err(error) => return Err(error),
                },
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

        let repository = Self {
            root,
            index_path,
            index,
        };
        if !repository.index_path.exists() {
            repository.save_index(&repository.index)?;
        }
        Ok(repository)
    }

    pub(crate) fn list(&self) -> Vec<ProfileRecord> {
        self.index.profiles.clone()
    }

    // 私有记录必须先安全落盘，公共索引最后提交；任一步失败都会删除本次创建的目录。
    pub(crate) fn create_subscription(
        &mut self,
        name: &str,
        source_url: &str,
        update_interval_minutes: u32,
        now: DateTime<Utc>,
    ) -> Result<ProfileRecord, AppError> {
        let name = validate_name(name)?;
        validate_update_interval(update_interval_minutes)?;
        self.ensure_unique_name(&name, None)?;
        let masked = mask_url(source_url)?;
        let profile = ProfileRecord::subscription(name, masked, update_interval_minutes, now);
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
        if private.schema_version != PROFILE_SCHEMA_VERSION {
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

    // 目录先改名为同根临时目录，索引提交失败时可以无损恢复，且 UUID 路径不会越出仓储根目录。
    pub(crate) fn delete(&mut self, id: ProfileId) -> Result<(), AppError> {
        if self.index.active_profile_id == Some(id) {
            return Err(AppError::ActiveProfileDelete);
        }
        if !self.index.profiles.iter().any(|profile| profile.id == id) {
            return Err(AppError::ProfileNotFound);
        }

        let profile_dir = self.profile_dir(id);
        let deleting_dir = self.root.join(format!("{id}.deleting"));
        if deleting_dir.exists() {
            fs::remove_dir_all(&deleting_dir)?;
        }
        fs::rename(&profile_dir, &deleting_dir)?;

        let mut next = self.index.clone();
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

#[cfg(test)]
mod tests {
    use super::ProfileRepository;
    use crate::profile::model::SubscriptionUsage;
    use chrono::{TimeZone, Utc};
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn creates_subscription_without_leaking_url_into_the_index() {
        let root = tempdir().unwrap();
        let mut repository = ProfileRepository::load(root.path().to_path_buf()).unwrap();
        let now = Utc.with_ymd_and_hms(2026, 6, 14, 1, 0, 0).unwrap();

        let profile = repository
            .create_subscription(
                "Primary",
                "https://example.com/sub?token=private-token",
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
    fn persists_rename_and_delete_operations() {
        let root = tempdir().unwrap();
        let mut repository = ProfileRepository::load(root.path().to_path_buf()).unwrap();
        let now = Utc.with_ymd_and_hms(2026, 6, 14, 1, 0, 0).unwrap();
        let profile = repository
            .create_subscription("Old", "https://example.com/sub", 60, now)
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
            .create_subscription("Primary", "https://example.com/one", 60, now)
            .unwrap();

        assert!(repository
            .create_subscription("primary", "https://example.com/two", 60, now)
            .is_err());
        repository
            .create_subscription("Ä", "https://example.com/three", 60, now)
            .unwrap();
        assert!(repository
            .create_subscription("ä", "https://example.com/four", 60, now)
            .is_err());
        assert!(repository
            .create_subscription("Other", "https://example.com/two", 1, now)
            .is_err());
    }

    #[test]
    fn refuses_to_delete_the_active_profile() {
        let root = tempdir().unwrap();
        let mut repository = ProfileRepository::load(root.path().to_path_buf()).unwrap();
        let now = Utc.with_ymd_and_hms(2026, 6, 14, 1, 0, 0).unwrap();
        let profile = repository
            .create_subscription("Primary", "https://example.com/sub", 60, now)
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
            .create_subscription("Primary", "https://example.com/sub", 60, now)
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
            .create_subscription("Primary", "https://example.com/sub?token=private", 60, now)
            .unwrap();
        let usage = SubscriptionUsage {
            upload: Some(1),
            download: Some(2),
            total: Some(3),
            expires_at: None,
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
}
