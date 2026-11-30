use serde::Serialize;
use thiserror::Error;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum SubscriptionFailureClass {
    Temporary,
    Authentication,
    Unavailable,
    TooLarge,
    Empty,
}

#[derive(Debug, Error)]
pub enum AppError {
    #[error("core state lock is unavailable")]
    StateUnavailable,
    #[error("invalid core transition: {from} -> {to}")]
    InvalidTransition { from: String, to: String },
    #[error("core is already stopped")]
    CoreAlreadyStopped,
    #[error("failed to launch mihomo core")]
    CoreLaunchFailed,
    #[error("mihomo controller did not become healthy")]
    CoreHealthFailed,
    #[error("failed to stop mihomo core")]
    CoreStopFailed,
    #[error("the TUN service is unavailable")]
    TunServiceUnavailable,
    #[error("the TUN service returned an invalid response")]
    TunServiceProtocolInvalid,
    #[error("the TUN service rejected the core operation")]
    TunServiceRejected,
    #[error("the core owner cannot change while a core is active")]
    #[allow(dead_code)]
    CoreOwnerConflict,
    #[error("a TUN transition is already active or cannot start from the current state")]
    TunTransitionInProgress,
    #[error("TUN recovery is required before another transition")]
    TunRecoveryRequired,
    #[error("the fixed routing data is missing, damaged, or has the wrong version")]
    RoutingAssetsInvalid,
    #[error("local and service routing data versions do not match")]
    RoutingAssetsVersionMismatch,
    #[error("the routing data update is not newer than the active version")]
    RoutingAssetsVersionNotNewer,
    #[error("the routing data update service is unavailable")]
    RoutingAssetsUpdateUnavailable,
    #[error("the previous routing data could not be restored")]
    RoutingAssetsRollbackFailed,
    #[error("restoring the bundled routing data requires explicit confirmation")]
    RoutingAssetsRestoreConfirmationRequired,
    #[error("routing overrides are invalid")]
    RoutingOverridesInvalid,
    #[error("routing overrides storage is corrupt")]
    RoutingOverridesCorrupt,
    #[error("routing overrides changed in another window")]
    RoutingOverridesConflict,
    #[error("a routing outbound is unavailable")]
    RoutingOutboundMissing,
    #[error("a custom routing group contains a cycle")]
    RoutingGroupCycle,
    #[error("a custom routing group expands to no nodes")]
    RoutingGroupEmpty,
    #[error("mihomo rejected the routing candidate")]
    RoutingCandidateRejected,
    #[error("routing rollback failed")]
    #[allow(dead_code)]
    RoutingApplyRollbackFailed,
    #[error("system proxy cannot be enabled while TUN capture is active")]
    TunSystemProxyConflict,
    #[error("a valid profile is required")]
    ProfileRequired,
    #[error("the active runtime configuration is invalid")]
    InvalidRuntimeConfig,
    #[error("follow profile routing requires profile rules with a MATCH fallback")]
    FollowProfileRulesRequired,
    #[error("mihomo rejected the candidate configuration: {0}")]
    #[allow(dead_code)]
    CoreConfigTestFailed(String),
    #[error("mihomo configuration check could not be launched")]
    CoreConfigTestLaunchFailed,
    #[error("mihomo configuration check timed out")]
    CoreConfigTestTimeout,
    #[error("mihomo configuration check exited unexpectedly")]
    CoreConfigTestProcessFailed,
    #[error("mihomo could not reload the active configuration")]
    #[allow(dead_code)]
    CoreReloadFailed,
    #[error("the previous active configuration could not be restored")]
    ProfileRollbackFailed,
    #[error("application path is unavailable: {0}")]
    PathUnavailable(String),
    #[error("failed to access application file")]
    FileAccess(#[source] std::io::Error),
    #[error("application settings are invalid")]
    InvalidSettings,
    #[error("failed to generate controller secret")]
    SecretGeneration,
    #[error("desktop integration failed")]
    DesktopIntegration,
    #[error("the Windows autostart state is unavailable")]
    AutostartUnavailable,
    #[error("the Windows autostart setting could not be updated")]
    AutostartUpdateFailed,
    #[error("failed to restrict sensitive file permissions")]
    SensitiveFilePermissions,
    #[error("profile index is corrupt")]
    ProfileIndexCorrupt,
    #[error("profile storage schema is not supported")]
    UnsupportedProfileSchema,
    #[error("profile storage is invalid")]
    ProfileStorageInvalid,
    #[error("profile was not found")]
    ProfileNotFound,
    #[error("profile name is invalid")]
    InvalidProfileName,
    #[error("profile name already exists")]
    ProfileNameConflict,
    #[error("profile update interval is invalid")]
    InvalidUpdateInterval,
    #[error("subscription URL is invalid")]
    InvalidSubscriptionUrl,
    #[error("subscription User-Agent is invalid")]
    InvalidSubscriptionUserAgent,
    #[error("the active profile cannot be deleted")]
    ActiveProfileDelete,
    #[error("the composite profile definition is invalid")]
    CompositeInvalid,
    #[error("a composite member is missing")]
    CompositeMemberMissing,
    #[error("a composite member has no runnable configuration")]
    CompositeMemberUnready,
    #[error("the profile is referenced by a composite profile")]
    CompositeMemberReferenced,
    #[error("the composite profile could not be generated")]
    CompositeGenerationFailed,
    #[error("subscription credentials were rejected")]
    SubscriptionAuthentication,
    #[error("subscription source is unavailable")]
    SubscriptionUnavailable,
    #[error("subscription update failed temporarily")]
    SubscriptionTemporary,
    #[error("subscription update was rate limited temporarily")]
    SubscriptionTemporaryRetry(u64),
    #[error("subscription update attempts failed: {detail}")]
    SubscriptionAttemptsFailed {
        detail: String,
        retry_after: Option<u64>,
        failure: SubscriptionFailureClass,
    },
    #[error("subscription response is too large")]
    SubscriptionTooLarge,
    #[error("subscription response is empty")]
    SubscriptionEmpty,
    #[error("local profile file is invalid")]
    LocalProfileInvalid,
    #[error("profile YAML is invalid")]
    InvalidProfileYaml,
    #[error("the import input is invalid")]
    ImportInputInvalid,
    #[error("the import format is not supported")]
    ImportFormatUnsupported,
    #[error("the import preview expired or was already used")]
    ImportPreviewExpired,
    #[error("the imported profile already exists")]
    ImportDuplicate,
    #[error("mihomo rejected the import candidate")]
    ImportCandidateRejected,
    #[error("the URL scheme is owned by another application")]
    UrlSchemeConflict,
    #[error("the URL scheme could not be registered")]
    UrlSchemeRegistrationFailed,
    #[error("mihomo controller is unavailable")]
    #[allow(dead_code)]
    ControllerUnavailable,
    #[error("the proxy group was not found")]
    #[allow(dead_code)]
    ProxyGroupNotFound,
    #[error("the proxy node was not found")]
    #[allow(dead_code)]
    ProxyNodeNotFound,
    #[error("the proxy group cannot be selected manually")]
    #[allow(dead_code)]
    ProxyGroupNotSelectable,
    #[error("mihomo did not confirm the proxy selection")]
    #[allow(dead_code)]
    ProxySelectionUnconfirmed,
    #[error("the proxy delay test timed out")]
    #[allow(dead_code)]
    DelayTestTimeout,
    #[error("routing policy is invalid")]
    InvalidRoutingPolicy,
    #[error("global proxy routing requires an available proxy outbound")]
    GlobalProxyUnavailable,
    #[error("rule check target is invalid")]
    InvalidRuleCheckTarget,
    #[error("rule checks are rate limited")]
    RuleCheckRateLimited,
    #[error("the DNS settings are invalid")]
    InvalidDnsSettings,
    #[error("the saved DNS server was not found")]
    DnsServerNotFound,
    #[error("the DNS server test failed")]
    DnsServerTestFailed,
    #[error("network settings are invalid")]
    InvalidNetworkSettings,
    #[error("TUN settings are invalid")]
    InvalidTunSettings,
    #[error("TUN exclusion CIDRs are invalid or exceed the limit")]
    TunExclusionInvalid,
    #[error("TUN exclusion conflicts with another entry")]
    TunExclusionConflict,
    #[error("TUN exclusion overlaps a reserved managed network")]
    TunExclusionReserved,
    #[error("TUN process direct rule is invalid")]
    TunProcessRuleInvalid,
    #[error("the running TUN configuration could not be reloaded")]
    TunExclusionReloadFailed,
    #[error("TUN exclusion rollback failed and recovery is required")]
    TunExclusionRecoveryRequired,
    #[error("enabling LAN access requires explicit confirmation")]
    LanConfirmationRequired,
    #[error("enabling experimental TUN requires explicit confirmation")]
    TunConfirmationRequired,
    #[error("mihomo core is not running")]
    CoreNotRunning,
    #[error("the delay test job was not found")]
    DelayJobNotFound,
    #[error("the proxy chain definition is invalid")]
    ChainInvalid,
    #[error("the proxy chain revision is stale")]
    ChainConflict,
    #[error("the proxy chain contains a cycle")]
    ChainCycle,
    #[error("a referenced proxy is missing")]
    ChainProxyMissing,
    #[error("a referenced proxy cannot be used in a chain")]
    ChainProxyUnsupported,
    #[error("mihomo rejected the proxy chain candidate")]
    ChainCandidateRejected,
    #[error("the speed test URL is unsafe")]
    SpeedTestUrlInvalid,
    #[error("the speed test timed out")]
    SpeedTestTimeout,
    #[error("the speed test was cancelled")]
    SpeedTestCancelled,
    #[error("the speed test result was invalidated")]
    SpeedTestInvalidated,
    #[error("a download speed test is already running")]
    SpeedTestInProgress,
    #[error("the speed test job was not found")]
    SpeedTestJobNotFound,
    #[error("the proxy bypass list is invalid")]
    InvalidProxyBypass,
    #[error("failed to read the current-user system proxy")]
    SystemProxyReadFailed,
    #[error("failed to write the current-user system proxy")]
    SystemProxyWriteFailed,
    #[error("failed to notify Windows about the system proxy change")]
    SystemProxyRefreshFailed,
    #[error("the system proxy ownership guard is corrupt")]
    SystemProxyGuardCorrupt,
    #[error("failed to restore the previous system proxy")]
    SystemProxyRestoreFailed,
    #[error("system proxy ownership was lost to an external change")]
    SystemProxyOwnershipLost,
    #[error("the system proxy requires a healthy mihomo core")]
    SystemProxyCoreUnavailable,
    #[error("monitoring payload is invalid")]
    MonitoringProtocolInvalid,
    #[error("application resource usage could not be read")]
    ApplicationResourceReadFailed,
    #[error("monitoring core is unavailable")]
    #[allow(dead_code)]
    MonitoringCoreUnavailable,
    #[error("monitoring stream failed")]
    #[allow(dead_code)]
    MonitoringStreamFailed,
    #[error("monitoring message is too large")]
    #[allow(dead_code)]
    MonitoringMessageTooLarge,
    #[error("monitoring consumer was not found")]
    MonitoringConsumerNotFound,
    #[error("the monitoring session is stale")]
    MonitoringSessionStale,
    #[error("the connection was not found")]
    ConnectionNotFound,
    #[error("mihomo did not confirm closing the connection")]
    ConnectionCloseUnconfirmed,
    #[error("connection close confirmation is invalid")]
    ConnectionConfirmationInvalid,
    #[error("recovery history is corrupt")]
    RecoveryHistoryCorrupt,
    #[error("diagnostic destination is invalid")]
    DiagnosticDestinationInvalid,
    #[error("diagnostic bundle contains sensitive content")]
    DiagnosticSensitiveContent,
    #[error("diagnostic export was cancelled")]
    DiagnosticCancelled,
    #[error("diagnostic export task was not found")]
    DiagnosticTaskNotFound,
    #[error("diagnostic export is already in progress")]
    DiagnosticExportInProgress,
    #[error("diagnostic bundle exceeds its size limit")]
    DiagnosticSizeLimit,
    #[error("the encrypted backup is invalid")]
    BackupInvalid,
    #[error("the backup password is incorrect or the backup was modified")]
    BackupAuthenticationFailed,
    #[error("the backup schema is not supported")]
    BackupSchemaUnsupported,
    #[error("the backup exceeds its size limit")]
    BackupTooLarge,
    #[error("the backup destination is invalid")]
    BackupDestinationInvalid,
    #[error("the backup restore failed")]
    BackupRestoreFailed,
    #[error("a backup operation is already in progress")]
    BackupInProgress,
    #[error("the backup operation was cancelled")]
    BackupCancelled,
    #[error("structured log storage is unavailable")]
    #[allow(dead_code)]
    LogStorageUnavailable,
    #[error("an update operation is already in progress")]
    UpdateInProgress,
    #[error("the update version is invalid")]
    UpdateVersionInvalid,
    #[error("the update version must be newer than the running version")]
    UpdateVersionNotNewer,
    #[error("the update install state is invalid")]
    UpdateStateInvalid,
    #[error("diagnostic export cleanup timed out")]
    UpdateDiagnosticCleanupTimeout,
    #[error("the system proxy could not be restored for update installation")]
    UpdateProxyRestoreFailed,
    #[error("mihomo could not be stopped for update installation")]
    UpdateCoreStopFailed,
    #[error("the runtime could not be restored after update preparation failed")]
    UpdateRecoveryFailed,
}

#[derive(Debug, Serialize)]
pub struct CommandError {
    pub code: &'static str,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

impl From<AppError> for CommandError {
    fn from(error: AppError) -> Self {
        let code = match &error {
            AppError::StateUnavailable => "state_unavailable",
            AppError::InvalidTransition { .. } => "invalid_transition",
            AppError::CoreAlreadyStopped => "core_already_stopped",
            AppError::CoreLaunchFailed => "core_launch_failed",
            AppError::CoreHealthFailed => "core_health_failed",
            AppError::CoreStopFailed => "core_stop_failed",
            AppError::TunServiceUnavailable => "tun_service_unavailable",
            AppError::TunServiceProtocolInvalid => "tun_service_protocol_invalid",
            AppError::TunServiceRejected => "tun_service_rejected",
            AppError::CoreOwnerConflict => "core_owner_conflict",
            AppError::TunTransitionInProgress => "tun_transition_in_progress",
            AppError::TunRecoveryRequired => "tun_recovery_required",
            AppError::RoutingAssetsInvalid => "routing_assets_invalid",
            AppError::RoutingAssetsVersionMismatch => "routing_assets_version_mismatch",
            AppError::RoutingAssetsVersionNotNewer => "routing_assets_version_not_newer",
            AppError::RoutingAssetsUpdateUnavailable => "routing_assets_update_unavailable",
            AppError::RoutingAssetsRollbackFailed => "routing_assets_rollback_failed",
            AppError::RoutingAssetsRestoreConfirmationRequired => {
                "routing_assets_restore_confirmation_required"
            }
            AppError::RoutingOverridesInvalid => "routing_overrides_invalid",
            AppError::RoutingOverridesCorrupt => "routing_overrides_corrupt",
            AppError::RoutingOverridesConflict => "routing_overrides_conflict",
            AppError::RoutingOutboundMissing => "routing_outbound_missing",
            AppError::RoutingGroupCycle => "routing_group_cycle",
            AppError::RoutingGroupEmpty => "routing_group_empty",
            AppError::RoutingCandidateRejected => "routing_candidate_rejected",
            AppError::RoutingApplyRollbackFailed => "routing_apply_rollback_failed",
            AppError::TunSystemProxyConflict => "tun_system_proxy_conflict",
            AppError::ProfileRequired => "profile_required",
            AppError::InvalidRuntimeConfig => "invalid_runtime_config",
            AppError::FollowProfileRulesRequired => "follow_profile_rules_required",
            AppError::CoreConfigTestFailed(_) => "core_config_test_failed",
            AppError::CoreConfigTestLaunchFailed => "core_config_test_launch_failed",
            AppError::CoreConfigTestTimeout => "core_config_test_timeout",
            AppError::CoreConfigTestProcessFailed => "core_config_test_process_failed",
            AppError::CoreReloadFailed => "core_reload_failed",
            AppError::ProfileRollbackFailed => "profile_rollback_failed",
            AppError::PathUnavailable(_) => "path_unavailable",
            AppError::FileAccess(_) => "file_access",
            AppError::InvalidSettings => "invalid_settings",
            AppError::SecretGeneration => "secret_generation",
            AppError::DesktopIntegration => "desktop_integration",
            AppError::AutostartUnavailable => "autostart_unavailable",
            AppError::AutostartUpdateFailed => "autostart_update_failed",
            AppError::SensitiveFilePermissions => "sensitive_file_permissions",
            AppError::ProfileIndexCorrupt => "profile_index_corrupt",
            AppError::UnsupportedProfileSchema => "unsupported_profile_schema",
            AppError::ProfileStorageInvalid => "profile_storage_invalid",
            AppError::ProfileNotFound => "profile_not_found",
            AppError::InvalidProfileName => "invalid_profile_name",
            AppError::ProfileNameConflict => "profile_name_conflict",
            AppError::InvalidUpdateInterval => "invalid_update_interval",
            AppError::InvalidSubscriptionUrl => "invalid_subscription_url",
            AppError::InvalidSubscriptionUserAgent => "invalid_subscription_user_agent",
            AppError::ActiveProfileDelete => "active_profile_delete",
            AppError::CompositeInvalid => "composite_invalid",
            AppError::CompositeMemberMissing => "composite_member_missing",
            AppError::CompositeMemberUnready => "composite_member_unready",
            AppError::CompositeMemberReferenced => "composite_member_referenced",
            AppError::CompositeGenerationFailed => "composite_generation_failed",
            AppError::SubscriptionAuthentication => "subscription_authentication",
            AppError::SubscriptionUnavailable => "subscription_unavailable",
            AppError::SubscriptionTemporary => "subscription_temporary",
            AppError::SubscriptionTemporaryRetry(_) => "subscription_temporary",
            AppError::SubscriptionAttemptsFailed { failure, .. } => match failure {
                SubscriptionFailureClass::Temporary => "subscription_temporary",
                SubscriptionFailureClass::Authentication => "subscription_authentication",
                SubscriptionFailureClass::Unavailable => "subscription_unavailable",
                SubscriptionFailureClass::TooLarge => "subscription_too_large",
                SubscriptionFailureClass::Empty => "subscription_empty",
            },
            AppError::SubscriptionTooLarge => "subscription_too_large",
            AppError::SubscriptionEmpty => "subscription_empty",
            AppError::LocalProfileInvalid => "local_profile_invalid",
            AppError::InvalidProfileYaml => "invalid_profile_yaml",
            AppError::ImportInputInvalid => "import_input_invalid",
            AppError::ImportFormatUnsupported => "import_format_unsupported",
            AppError::ImportPreviewExpired => "import_preview_expired",
            AppError::ImportDuplicate => "import_duplicate",
            AppError::ImportCandidateRejected => "import_candidate_rejected",
            AppError::UrlSchemeConflict => "url_scheme_conflict",
            AppError::UrlSchemeRegistrationFailed => "url_scheme_registration_failed",
            AppError::ControllerUnavailable => "controller_unavailable",
            AppError::ProxyGroupNotFound => "proxy_group_not_found",
            AppError::ProxyNodeNotFound => "proxy_node_not_found",
            AppError::ProxyGroupNotSelectable => "proxy_group_not_selectable",
            AppError::ProxySelectionUnconfirmed => "proxy_selection_unconfirmed",
            AppError::DelayTestTimeout => "delay_test_timeout",
            AppError::InvalidRoutingPolicy => "invalid_routing_policy",
            AppError::GlobalProxyUnavailable => "global_proxy_unavailable",
            AppError::InvalidRuleCheckTarget => "invalid_rule_check_target",
            AppError::RuleCheckRateLimited => "rule_check_rate_limited",
            AppError::InvalidDnsSettings => "invalid_dns_settings",
            AppError::DnsServerNotFound => "dns_server_not_found",
            AppError::DnsServerTestFailed => "dns_server_test_failed",
            AppError::InvalidNetworkSettings => "invalid_network_settings",
            AppError::InvalidTunSettings => "invalid_tun_settings",
            AppError::TunExclusionInvalid => "tun_exclusion_invalid",
            AppError::TunExclusionConflict => "tun_exclusion_conflict",
            AppError::TunExclusionReserved => "tun_exclusion_reserved",
            AppError::TunProcessRuleInvalid => "tun_process_rule_invalid",
            AppError::TunExclusionReloadFailed => "tun_exclusion_reload_failed",
            AppError::TunExclusionRecoveryRequired => "tun_exclusion_recovery_required",
            AppError::LanConfirmationRequired => "lan_confirmation_required",
            AppError::TunConfirmationRequired => "tun_confirmation_required",
            AppError::CoreNotRunning => "core_not_running",
            AppError::DelayJobNotFound => "delay_job_not_found",
            AppError::ChainInvalid => "chain_invalid",
            AppError::ChainConflict => "chain_conflict",
            AppError::ChainCycle => "chain_cycle",
            AppError::ChainProxyMissing => "chain_proxy_missing",
            AppError::ChainProxyUnsupported => "chain_proxy_unsupported",
            AppError::ChainCandidateRejected => "chain_candidate_rejected",
            AppError::SpeedTestUrlInvalid => "speed_test_url_invalid",
            AppError::SpeedTestTimeout => "speed_test_timeout",
            AppError::SpeedTestCancelled => "speed_test_cancelled",
            AppError::SpeedTestInvalidated => "speed_test_invalidated",
            AppError::SpeedTestInProgress => "speed_test_in_progress",
            AppError::SpeedTestJobNotFound => "speed_test_job_not_found",
            AppError::InvalidProxyBypass => "invalid_proxy_bypass",
            AppError::SystemProxyReadFailed => "system_proxy_read_failed",
            AppError::SystemProxyWriteFailed => "system_proxy_write_failed",
            AppError::SystemProxyRefreshFailed => "system_proxy_refresh_failed",
            AppError::SystemProxyGuardCorrupt => "system_proxy_guard_corrupt",
            AppError::SystemProxyRestoreFailed => "system_proxy_restore_failed",
            AppError::SystemProxyOwnershipLost => "system_proxy_ownership_lost",
            AppError::SystemProxyCoreUnavailable => "system_proxy_core_unavailable",
            AppError::MonitoringProtocolInvalid => "monitoring_protocol_invalid",
            AppError::ApplicationResourceReadFailed => "application_resource_read_failed",
            AppError::MonitoringCoreUnavailable => "monitoring_core_unavailable",
            AppError::MonitoringStreamFailed => "monitoring_stream_failed",
            AppError::MonitoringMessageTooLarge => "monitoring_message_too_large",
            AppError::MonitoringConsumerNotFound => "monitoring_consumer_not_found",
            AppError::MonitoringSessionStale => "monitoring_session_stale",
            AppError::ConnectionNotFound => "connection_not_found",
            AppError::ConnectionCloseUnconfirmed => "connection_close_unconfirmed",
            AppError::ConnectionConfirmationInvalid => "connection_confirmation_invalid",
            AppError::RecoveryHistoryCorrupt => "recovery_history_corrupt",
            AppError::DiagnosticDestinationInvalid => "diagnostic_destination_invalid",
            AppError::DiagnosticSensitiveContent => "diagnostic_sensitive_content",
            AppError::DiagnosticCancelled => "diagnostic_cancelled",
            AppError::DiagnosticTaskNotFound => "diagnostic_task_not_found",
            AppError::DiagnosticExportInProgress => "diagnostic_export_in_progress",
            AppError::DiagnosticSizeLimit => "diagnostic_size_limit",
            AppError::BackupInvalid => "backup_invalid",
            AppError::BackupAuthenticationFailed => "backup_authentication_failed",
            AppError::BackupSchemaUnsupported => "backup_schema_unsupported",
            AppError::BackupTooLarge => "backup_too_large",
            AppError::BackupDestinationInvalid => "backup_destination_invalid",
            AppError::BackupRestoreFailed => "backup_restore_failed",
            AppError::BackupInProgress => "backup_in_progress",
            AppError::BackupCancelled => "backup_cancelled",
            AppError::LogStorageUnavailable => "log_storage_unavailable",
            AppError::UpdateInProgress => "update_in_progress",
            AppError::UpdateVersionInvalid => "update_version_invalid",
            AppError::UpdateVersionNotNewer => "update_version_not_newer",
            AppError::UpdateStateInvalid => "update_state_invalid",
            AppError::UpdateDiagnosticCleanupTimeout => "update_diagnostic_cleanup_timeout",
            AppError::UpdateProxyRestoreFailed => "update_proxy_restore_failed",
            AppError::UpdateCoreStopFailed => "update_core_stop_failed",
            AppError::UpdateRecoveryFailed => "update_recovery_failed",
        };

        let message = match &error {
            AppError::CoreLaunchFailed => "mihomo core could not be launched".to_string(),
            AppError::CoreHealthFailed => "mihomo controller did not become healthy".to_string(),
            AppError::CoreStopFailed => "mihomo core could not be stopped".to_string(),
            AppError::ProfileRequired => {
                "add or import a valid profile before starting mihomo".to_string()
            }
            AppError::InvalidRuntimeConfig => "the active profile is not safe to run".to_string(),
            AppError::FollowProfileRulesRequired => {
                "this profile has no routing rules or MATCH fallback for follow-profile routing"
                    .to_string()
            }
            AppError::CoreConfigTestFailed(_) => {
                "mihomo rejected the candidate profile".to_string()
            }
            AppError::CoreConfigTestLaunchFailed => {
                "mihomo could not start the profile configuration check".to_string()
            }
            AppError::CoreConfigTestTimeout => {
                "mihomo did not finish the profile configuration check in time".to_string()
            }
            AppError::CoreConfigTestProcessFailed => {
                "mihomo exited unexpectedly during the profile configuration check".to_string()
            }
            AppError::CoreReloadFailed => "mihomo could not reload the active profile".to_string(),
            AppError::ProfileRollbackFailed => {
                "the previous active profile could not be restored".to_string()
            }
            AppError::PathUnavailable(_) => "application directory is unavailable".to_string(),
            AppError::FileAccess(_) => "application storage is unavailable".to_string(),
            AppError::SecretGeneration => "controller secret could not be prepared".to_string(),
            AppError::DesktopIntegration => "desktop integration is unavailable".to_string(),
            AppError::SensitiveFilePermissions => {
                "sensitive application storage is not private".to_string()
            }
            AppError::ProfileIndexCorrupt => {
                "the profile index is damaged and was backed up".to_string()
            }
            AppError::UnsupportedProfileSchema => {
                "the profile storage version is not supported".to_string()
            }
            AppError::ProfileStorageInvalid => "profile storage is invalid".to_string(),
            AppError::ProfileNotFound => "the requested profile does not exist".to_string(),
            AppError::InvalidProfileName => "profile name must be 1 to 80 characters".to_string(),
            AppError::ProfileNameConflict => "profile name already exists".to_string(),
            AppError::InvalidUpdateInterval => {
                "profile update interval must be between 15 and 10080 minutes".to_string()
            }
            AppError::InvalidSubscriptionUrl => {
                "subscription URL must use HTTP or HTTPS".to_string()
            }
            AppError::InvalidSubscriptionUserAgent => {
                "subscription User-Agent must be 1 to 256 valid header characters".to_string()
            }
            AppError::ActiveProfileDelete => {
                "switch to another profile before deleting the active profile".to_string()
            }
            AppError::CompositeInvalid => "the composite profile definition is invalid".to_string(),
            AppError::CompositeMemberMissing => {
                "a selected composite member no longer exists".to_string()
            }
            AppError::CompositeMemberUnready => {
                "every enabled composite member needs a runnable configuration".to_string()
            }
            AppError::CompositeMemberReferenced => {
                "remove this profile from its composite profiles before deleting it".to_string()
            }
            AppError::CompositeGenerationFailed => {
                "the composite profile could not be generated safely".to_string()
            }
            AppError::SubscriptionAuthentication => {
                "subscription credentials were rejected".to_string()
            }
            AppError::SubscriptionUnavailable => {
                "the subscription source is unavailable".to_string()
            }
            AppError::SubscriptionTemporary => {
                "the subscription update failed temporarily".to_string()
            }
            AppError::SubscriptionTemporaryRetry(_) => {
                "the subscription update failed temporarily".to_string()
            }
            AppError::SubscriptionAttemptsFailed { .. } => {
                "the subscription update failed on every available route".to_string()
            }
            AppError::SubscriptionTooLarge => {
                "the subscription response exceeds the size limit".to_string()
            }
            AppError::SubscriptionEmpty => "the subscription response is empty".to_string(),
            AppError::LocalProfileInvalid => "select a readable YAML profile file".to_string(),
            AppError::InvalidProfileYaml => {
                "the profile YAML structure is invalid or unsupported".to_string()
            }
            AppError::ControllerUnavailable => {
                "mihomo controller is unavailable; start or restart the core".to_string()
            }
            AppError::ProxyGroupNotFound => {
                "the requested proxy group is no longer available".to_string()
            }
            AppError::ProxyNodeNotFound => {
                "the requested proxy node is no longer available".to_string()
            }
            AppError::ProxyGroupNotSelectable => {
                "this proxy group is managed automatically".to_string()
            }
            AppError::ProxySelectionUnconfirmed => {
                "mihomo did not confirm the requested proxy selection".to_string()
            }
            AppError::DelayTestTimeout => "the proxy delay test timed out".to_string(),
            AppError::InvalidRoutingPolicy => "the requested routing policy is invalid".to_string(),
            AppError::GlobalProxyUnavailable => {
                "select a profile with an available proxy before using global proxy routing"
                    .to_string()
            }
            AppError::InvalidNetworkSettings => {
                "network settings are invalid or unsupported".to_string()
            }
            AppError::InvalidDnsSettings => "DNS settings are invalid or unsupported".to_string(),
            AppError::DnsServerNotFound => "the saved DNS server no longer exists".to_string(),
            AppError::DnsServerTestFailed => {
                "the DNS server did not answer the fixed test query".to_string()
            }
            AppError::InvalidTunSettings => "TUN settings are invalid or unsupported".to_string(),
            AppError::LanConfirmationRequired => {
                "confirm the LAN exposure warning before enabling access".to_string()
            }
            AppError::TunConfirmationRequired => {
                "confirm the experimental TUN network warning before enabling it".to_string()
            }
            AppError::CoreNotRunning => "start the mihomo core and try again".to_string(),
            AppError::DelayJobNotFound => "the delay test job is no longer active".to_string(),
            AppError::ChainInvalid => "the proxy chain definition is invalid".to_string(),
            AppError::ChainConflict => "the proxy chain changed; refresh and retry".to_string(),
            AppError::ChainCycle => "the proxy chain would create a loop".to_string(),
            AppError::ChainProxyMissing => "a referenced proxy is no longer available".to_string(),
            AppError::ChainProxyUnsupported => {
                "the selected proxy cannot be chained safely".to_string()
            }
            AppError::ChainCandidateRejected => {
                "mihomo rejected the proxy chain candidate".to_string()
            }
            AppError::SpeedTestUrlInvalid => "the speed test URL is unsafe".to_string(),
            AppError::SpeedTestTimeout => "the speed test reached its time limit".to_string(),
            AppError::SpeedTestCancelled => "the speed test was cancelled".to_string(),
            AppError::SpeedTestInvalidated => {
                "the active proxy changed during the speed test".to_string()
            }
            AppError::SpeedTestInProgress => "a download speed test is already running".to_string(),
            AppError::SpeedTestJobNotFound => "the speed test job is no longer active".to_string(),
            AppError::InvalidProxyBypass => {
                "use at most 128 valid bypass entries without semicolons".to_string()
            }
            AppError::SystemProxyGuardCorrupt => {
                "system proxy ownership cannot be verified; no settings were changed".to_string()
            }
            AppError::SystemProxyOwnershipLost => {
                "another application changed the system proxy; clashT left it untouched".to_string()
            }
            AppError::SystemProxyCoreUnavailable => {
                "start the mihomo core before enabling the system proxy".to_string()
            }
            _ => error.to_string(),
        };

        let detail = match &error {
            AppError::CoreConfigTestFailed(detail) => Some(detail.clone()),
            AppError::SubscriptionAttemptsFailed { detail, .. } => Some(detail.clone()),
            _ => None,
        };

        Self {
            code,
            message,
            detail,
        }
    }
}

impl From<std::io::Error> for AppError {
    fn from(error: std::io::Error) -> Self {
        Self::FileAccess(error)
    }
}

#[cfg(test)]
mod tests {
    use super::{AppError, CommandError};

    #[test]
    fn exposes_stable_error_codes() {
        let error = CommandError::from(AppError::CoreAlreadyStopped);

        assert_eq!(error.code, "core_already_stopped");
        assert_eq!(error.message, "core is already stopped");

        let recovery = CommandError::from(AppError::UpdateRecoveryFailed);
        assert_eq!(recovery.code, "update_recovery_failed");

        let conflict = CommandError::from(AppError::TunSystemProxyConflict);
        assert_eq!(conflict.code, "tun_system_proxy_conflict");

        assert_eq!(
            CommandError::from(AppError::AutostartUnavailable).code,
            "autostart_unavailable"
        );
        assert_eq!(
            CommandError::from(AppError::AutostartUpdateFailed).code,
            "autostart_update_failed"
        );
        let follow_profile = CommandError::from(AppError::FollowProfileRulesRequired);
        assert_eq!(follow_profile.code, "follow_profile_rules_required");
        assert_eq!(
            follow_profile.message,
            "this profile has no routing rules or MATCH fallback for follow-profile routing"
        );
    }

    #[test]
    fn exposes_profile_required_without_a_private_path() {
        let error = CommandError::from(AppError::ProfileRequired);

        assert_eq!(error.code, "profile_required");
        assert_eq!(
            error.message,
            "add or import a valid profile before starting mihomo"
        );
    }

    #[test]
    fn exposes_distinct_configuration_check_error_codes() {
        assert_eq!(
            CommandError::from(AppError::CoreConfigTestFailed("invalid cipher".to_string())).code,
            "core_config_test_failed"
        );
        assert_eq!(
            CommandError::from(AppError::CoreConfigTestFailed("invalid cipher".to_string()))
                .detail
                .as_deref(),
            Some("invalid cipher")
        );
        assert_eq!(
            CommandError::from(AppError::CoreConfigTestLaunchFailed).code,
            "core_config_test_launch_failed"
        );
        assert_eq!(
            CommandError::from(AppError::CoreConfigTestTimeout).code,
            "core_config_test_timeout"
        );
        assert_eq!(
            CommandError::from(AppError::CoreConfigTestProcessFailed).code,
            "core_config_test_process_failed"
        );
    }

    #[test]
    fn subscription_url_errors_do_not_echo_credentials() {
        let error = CommandError::from(AppError::InvalidSubscriptionUrl);

        assert_eq!(error.code, "invalid_subscription_url");
        assert!(!error.message.contains("token"));
        assert!(!error.message.contains("http"));
    }

    #[test]
    fn yaml_validation_errors_do_not_echo_profile_content() {
        let error = CommandError::from(AppError::InvalidProfileYaml);

        assert_eq!(error.code, "invalid_profile_yaml");
        assert!(!error.message.contains("password"));
        assert!(!error.message.contains("uuid"));
    }
}
