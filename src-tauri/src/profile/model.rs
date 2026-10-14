use std::{fmt, str::FromStr};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub(crate) const PROFILE_SCHEMA_VERSION: u16 = 2;
pub(crate) const COMPOSITE_SCHEMA_VERSION: u16 = 1;
pub(crate) const DEFAULT_SUBSCRIPTION_USER_AGENT: &str = "mihomo";

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(transparent)]
pub(crate) struct ProfileId(Uuid);

impl ProfileId {
    pub(crate) fn new() -> Self {
        Self(Uuid::new_v4())
    }
}

impl fmt::Display for ProfileId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

impl FromStr for ProfileId {
    type Err = uuid::Error;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Uuid::parse_str(value).map(Self)
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ProfileSourceKind {
    Subscription,
    Local,
    Composite,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ProfileStatus {
    Pending,
    Ready,
    Degraded,
    Updating,
    Invalid,
    Failed,
    Disabled,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct SubscriptionUsage {
    pub upload: Option<u64>,
    pub download: Option<u64>,
    pub total: Option<u64>,
    pub expires_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub remaining_label: Option<String>,
    #[serde(default)]
    pub expires_label: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct ProfileRecord {
    pub id: ProfileId,
    pub name: String,
    pub source_kind: ProfileSourceKind,
    pub status: ProfileStatus,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub last_success_at: Option<DateTime<Utc>>,
    pub masked_source_url: Option<String>,
    #[serde(default)]
    pub subscription_user_agent: Option<String>,
    pub update_interval_minutes: Option<u32>,
    #[serde(default)]
    pub suggested_update_interval_minutes: Option<u32>,
    pub next_update_at: Option<DateTime<Utc>>,
    pub consecutive_failures: u32,
    pub last_error: Option<String>,
    #[serde(default)]
    pub last_error_detail: Option<String>,
    #[serde(default)]
    pub update_paused_reason: Option<String>,
    pub subscription_usage: SubscriptionUsage,
    pub config_version: u64,
    pub config_hash: Option<String>,
    #[serde(default)]
    pub composite_member_count: u16,
    #[serde(default)]
    pub referenced_by_count: u16,
}

impl ProfileRecord {
    pub(crate) fn subscription(
        name: String,
        masked_source_url: String,
        update_interval_minutes: u32,
        now: DateTime<Utc>,
    ) -> Self {
        Self {
            id: ProfileId::new(),
            name,
            source_kind: ProfileSourceKind::Subscription,
            status: ProfileStatus::Pending,
            created_at: now,
            updated_at: now,
            last_success_at: None,
            masked_source_url: Some(masked_source_url),
            subscription_user_agent: Some(DEFAULT_SUBSCRIPTION_USER_AGENT.to_string()),
            update_interval_minutes: Some(update_interval_minutes),
            suggested_update_interval_minutes: None,
            next_update_at: Some(now),
            consecutive_failures: 0,
            last_error: None,
            last_error_detail: None,
            update_paused_reason: None,
            subscription_usage: SubscriptionUsage::default(),
            config_version: 0,
            config_hash: None,
            composite_member_count: 0,
            referenced_by_count: 0,
        }
    }

    pub(crate) fn local(name: String, now: DateTime<Utc>) -> Self {
        Self {
            id: ProfileId::new(),
            name,
            source_kind: ProfileSourceKind::Local,
            status: ProfileStatus::Pending,
            created_at: now,
            updated_at: now,
            last_success_at: None,
            masked_source_url: None,
            subscription_user_agent: None,
            update_interval_minutes: None,
            suggested_update_interval_minutes: None,
            next_update_at: None,
            consecutive_failures: 0,
            last_error: None,
            last_error_detail: None,
            update_paused_reason: None,
            subscription_usage: SubscriptionUsage::default(),
            config_version: 0,
            config_hash: None,
            composite_member_count: 0,
            referenced_by_count: 0,
        }
    }

    pub(crate) fn composite(name: String, member_count: u16, now: DateTime<Utc>) -> Self {
        let mut record = Self::local(name, now);
        record.source_kind = ProfileSourceKind::Composite;
        record.composite_member_count = member_count;
        record
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CompositeDefinition {
    pub schema_version: u16,
    pub profile_id: ProfileId,
    pub revision: u64,
    pub members: Vec<CompositeMember>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CompositeMember {
    pub profile_id: ProfileId,
    pub alias: String,
    pub enabled: bool,
    pub order: u16,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct ProfileIndex {
    pub schema_version: u16,
    pub active_profile_id: Option<ProfileId>,
    pub profiles: Vec<ProfileRecord>,
}

impl Default for ProfileIndex {
    fn default() -> Self {
        Self {
            schema_version: PROFILE_SCHEMA_VERSION,
            active_profile_id: None,
            profiles: Vec::new(),
        }
    }
}

#[derive(Clone, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct PrivateProfileRecord {
    pub schema_version: u16,
    pub source_url: String,
}

impl PrivateProfileRecord {
    pub(crate) fn subscription(source_url: String) -> Self {
        Self {
            schema_version: PROFILE_SCHEMA_VERSION,
            source_url,
        }
    }
}

impl fmt::Debug for PrivateProfileRecord {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PrivateProfileRecord")
            .field("schema_version", &self.schema_version)
            .field("source_url", &"[REDACTED]")
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::{PrivateProfileRecord, ProfileId, ProfileIndex, PROFILE_SCHEMA_VERSION};
    use std::str::FromStr;

    #[test]
    fn profile_ids_round_trip_as_uuid_strings() {
        let id = ProfileId::new();
        let encoded = serde_json::to_string(&id).unwrap();
        let decoded: ProfileId = serde_json::from_str(&encoded).unwrap();

        assert_eq!(decoded, id);
        assert_eq!(encoded.len(), 38);
    }

    #[test]
    fn profile_ids_reject_path_like_values() {
        assert!(ProfileId::from_str("../outside").is_err());
        assert!(ProfileId::from_str("C:\\outside").is_err());
    }

    #[test]
    fn empty_index_uses_the_current_schema() {
        let index = ProfileIndex::default();

        assert_eq!(index.schema_version, PROFILE_SCHEMA_VERSION);
        assert!(index.active_profile_id.is_none());
        assert!(index.profiles.is_empty());
    }

    #[test]
    fn private_records_redact_debug_output() {
        let record =
            PrivateProfileRecord::subscription("https://example.com/sub?token=private".to_string());

        let output = format!("{record:?}");
        assert!(!output.contains("private"));
        assert!(output.contains("[REDACTED]"));
    }
}
