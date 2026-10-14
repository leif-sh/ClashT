use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use serde_yaml_ng::Value;
use tauri::{AppHandle, Emitter, Manager};

use crate::{
    core::CoreManager,
    error::{AppError, CommandError},
    paths::AppPaths,
    profile::ProfileService,
    routing_overrides::{
        OutboundCatalog, OutboundCatalogEntry, RoutingOverrideRepository, RoutingOverrideSet,
        RoutingValidationSummary, RuleMatcher, RuleOverride,
    },
    runtime::{NetworkSettingsRepository, RuntimeCoordinator, RuntimeMaterializer},
    security::ControllerSecret,
    tun::TunSettingsRepository,
};

const CHANGED_EVENT: &str = "routing://overrides-changed";

pub(crate) struct RoutingOverrideDiagnosticState {
    pub(crate) schema_version: u16,
    pub(crate) revision: u64,
    pub(crate) rule_count: usize,
    pub(crate) group_count: usize,
    pub(crate) validation_valid: bool,
    pub(crate) validation_issue_count: usize,
}

#[derive(Serialize)]
pub struct RoutingOverridesDto {
    set: RoutingOverrideSet,
    validation: RoutingValidationSummary,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApplyRoutingOverridesInput {
    expected_revision: u64,
    set: RoutingOverrideSet,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreviewRoutingRuleInput {
    rule: RuleOverride,
    target: String,
    set: RoutingOverrideSet,
}

#[derive(Serialize)]
pub struct RoutingRulePreviewDto {
    materialized_rule: String,
    matches: Option<bool>,
}

#[tauri::command]
pub fn get_routing_overrides(app: AppHandle) -> Result<RoutingOverridesDto, CommandError> {
    let set = app
        .state::<Mutex<RoutingOverrideRepository>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .get();
    let validation = validation_for_active_profile(&app, &set)?;
    Ok(RoutingOverridesDto { set, validation })
}

#[tauri::command]
pub fn validate_routing_overrides(
    app: AppHandle,
    set: RoutingOverrideSet,
) -> Result<RoutingValidationSummary, CommandError> {
    Ok(validation_for_active_profile(&app, &set)?)
}

#[tauri::command]
pub fn get_outbound_catalog(app: AppHandle) -> Result<Vec<OutboundCatalogEntry>, CommandError> {
    let set = app
        .state::<Mutex<RoutingOverrideRepository>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .get();
    Ok(catalog_for_active_profile(&app, &set)?.entries())
}

#[tauri::command]
pub fn preview_routing_rule(
    input: PreviewRoutingRuleInput,
) -> Result<RoutingRulePreviewDto, CommandError> {
    input.set.validate_shape()?;
    let outbound = match input.rule.outbound.as_str() {
        "builtin:direct" => "DIRECT".to_owned(),
        "builtin:reject" => "REJECT".to_owned(),
        value if value.starts_with("source_node:") => value[12..].to_owned(),
        value if value.starts_with("source_group:") => value[13..].to_owned(),
        value if value.starts_with("custom_group:") => {
            let id = uuid::Uuid::parse_str(&value[13..])
                .map_err(|_| AppError::RoutingOutboundMissing)?;
            input
                .set
                .groups
                .iter()
                .find(|group| group.id == id && group.enabled)
                .map(|group| group.name.clone())
                .ok_or(AppError::RoutingOutboundMissing)?
        }
        _ => return Err(AppError::RoutingOutboundMissing.into()),
    };
    let value = input.rule.matcher.value().trim();
    let materialized_rule = match &input.rule.matcher {
        RuleMatcher::Domain(_) => format!("DOMAIN,{value},{outbound}"),
        RuleMatcher::DomainSuffix(_) => {
            format!("DOMAIN-SUFFIX,{},{outbound}", value.trim_start_matches('.'))
        }
        RuleMatcher::IpCidr(_) if value.contains(':') => {
            format!("IP-CIDR6,{value},{outbound},no-resolve")
        }
        RuleMatcher::IpCidr(_) => format!("IP-CIDR,{value},{outbound},no-resolve"),
        RuleMatcher::GeoSite(_) => format!("GEOSITE,{value},{outbound}"),
        RuleMatcher::GeoIp(_) => format!("GEOIP,{value},{outbound},no-resolve"),
        RuleMatcher::ProcessName(_) => format!("PROCESS-NAME,{value},{outbound}"),
        RuleMatcher::ProcessPath(_) => format!("PROCESS-PATH,{value},{outbound}"),
    };
    let matches = preview_match(&input.rule.matcher, input.target.trim());
    Ok(RoutingRulePreviewDto {
        materialized_rule,
        matches,
    })
}

#[tauri::command]
pub async fn apply_routing_overrides(
    app: AppHandle,
    input: ApplyRoutingOverridesInput,
) -> Result<RoutingOverridesDto, CommandError> {
    let event_app = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || apply_blocking(&app, input))
        .await
        .map_err(|_| CommandError::from(AppError::StateUnavailable))??;
    event_app
        .emit(CHANGED_EVENT, &result)
        .map_err(|_| CommandError::from(AppError::StateUnavailable))?;
    Ok(result)
}

fn apply_blocking(
    app: &AppHandle,
    input: ApplyRoutingOverridesInput,
) -> Result<RoutingOverridesDto, CommandError> {
    input.set.validate_shape()?;
    if input.expected_revision != input.set.revision {
        return Err(AppError::RoutingOverridesConflict.into());
    }
    let coordinator = app.state::<Mutex<RuntimeCoordinator>>();
    let _coordinator = coordinator.lock().map_err(|_| AppError::StateUnavailable)?;
    let paths = app.state::<AppPaths>();
    let secret = app.state::<ControllerSecret>();
    let settings = app
        .state::<Mutex<NetworkSettingsRepository>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .get();
    let tun = app
        .state::<Mutex<TunSettingsRepository>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .get();
    if app
        .state::<Mutex<RoutingOverrideRepository>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .get()
        .revision
        != input.expected_revision
    {
        return Err(AppError::RoutingOverridesConflict.into());
    }
    let profiles_state = app.state::<Mutex<ProfileService>>();
    let mut profiles = profiles_state
        .lock()
        .map_err(|_| AppError::StateUnavailable)?;
    let profile_id = profiles
        .active_profile_id()
        .ok_or(AppError::ProfileRequired)?;
    let generated = profiles.generated_config_path(profile_id)?;
    let validation = validation_from_path(&generated, &input.set)?;
    if !validation.valid {
        return Err(validation_error(&validation).into());
    }
    let candidate = paths.runtime.join("candidate-routing-overrides.yaml");
    RuntimeMaterializer::materialize_with_overrides_and_chains(
        &generated,
        &candidate,
        &settings,
        &tun,
        secret.value(),
        &input.set,
        Some(profile_id),
        &app.state::<Mutex<crate::proxy::ChainRepository>>()
            .lock()
            .map_err(|_| AppError::StateUnavailable)?
            .definitions(),
    )?;
    let core_state = app.state::<Mutex<CoreManager>>();
    let mut core = core_state.lock().map_err(|_| AppError::StateUnavailable)?;
    core.test_config(app, &candidate)
        .map_err(|_| AppError::RoutingCandidateRejected)?;
    let expected_revision = input.expected_revision;
    let candidate_set = input.set;
    if let Err(error) = profiles.apply_active_runtime_candidate(
        profile_id,
        &candidate,
        &paths.active_config_file(),
        &paths.previous_active_config_file(),
        &mut *core,
        || {
            app.state::<Mutex<RoutingOverrideRepository>>()
                .lock()
                .map_err(|_| AppError::StateUnavailable)?
                .update(expected_revision, candidate_set)
                .map(|_| ())
        },
    ) {
        return Err(match error {
            AppError::ProfileRollbackFailed => AppError::RoutingApplyRollbackFailed,
            other => other,
        }
        .into());
    }
    let set = app
        .state::<Mutex<RoutingOverrideRepository>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .get();
    Ok(RoutingOverridesDto {
        // The coordinator keeps the profile stable; reuse candidate validation to avoid
        // acquiring the ProfileService mutex again while its guard is still held.
        validation,
        set,
    })
}

fn catalog_for_active_profile(
    app: &AppHandle,
    set: &RoutingOverrideSet,
) -> Result<OutboundCatalog, AppError> {
    let profiles = app.state::<Mutex<ProfileService>>();
    let profiles = profiles.lock().map_err(|_| AppError::StateUnavailable)?;
    let Some(id) = profiles.active_profile_id() else {
        return OutboundCatalog::from_root(&serde_yaml_ng::Mapping::new(), set);
    };
    let path = profiles.generated_config_path(id)?;
    let bytes = std::fs::read(path)?;
    let document: Value =
        serde_yaml_ng::from_slice(&bytes).map_err(|_| AppError::InvalidRuntimeConfig)?;
    let root = document
        .as_mapping()
        .ok_or(AppError::InvalidRuntimeConfig)?;
    OutboundCatalog::from_root(root, set)
}

fn validation_for_active_profile(
    app: &AppHandle,
    set: &RoutingOverrideSet,
) -> Result<RoutingValidationSummary, AppError> {
    Ok(catalog_for_active_profile(app, set)?.validate(set))
}

fn validation_from_path(
    path: &std::path::Path,
    set: &RoutingOverrideSet,
) -> Result<RoutingValidationSummary, AppError> {
    let document: Value = serde_yaml_ng::from_slice(&std::fs::read(path)?)
        .map_err(|_| AppError::InvalidRuntimeConfig)?;
    let root = document
        .as_mapping()
        .ok_or(AppError::InvalidRuntimeConfig)?;
    Ok(OutboundCatalog::from_root(root, set)?.validate(set))
}

fn validation_error(summary: &RoutingValidationSummary) -> AppError {
    match summary.issues.first().map(|issue| issue.code) {
        Some("routing_group_cycle") => AppError::RoutingGroupCycle,
        Some("routing_group_empty") => AppError::RoutingGroupEmpty,
        Some("routing_outbound_missing") => AppError::RoutingOutboundMissing,
        _ => AppError::RoutingOverridesInvalid,
    }
}

fn preview_match(matcher: &RuleMatcher, target: &str) -> Option<bool> {
    match matcher {
        RuleMatcher::Domain(value) => Some(target.eq_ignore_ascii_case(value)),
        RuleMatcher::DomainSuffix(value) => {
            let suffix = value.trim_start_matches('.').to_ascii_lowercase();
            let target = target.to_ascii_lowercase();
            Some(target == suffix || target.ends_with(&format!(".{suffix}")))
        }
        RuleMatcher::IpCidr(_) | RuleMatcher::GeoSite(_) | RuleMatcher::GeoIp(_) => None,
        RuleMatcher::ProcessName(value) | RuleMatcher::ProcessPath(value) => {
            Some(target.eq_ignore_ascii_case(value))
        }
    }
}

pub(crate) fn diagnostic_state(
    app: &AppHandle,
) -> Result<RoutingOverrideDiagnosticState, AppError> {
    let set = app
        .state::<Mutex<RoutingOverrideRepository>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .get();
    let validation = validation_for_active_profile(app, &set)?;
    Ok(RoutingOverrideDiagnosticState {
        schema_version: set.schema_version,
        revision: set.revision,
        rule_count: set.rules.len(),
        group_count: set.groups.len(),
        validation_valid: validation.valid,
        validation_issue_count: validation.issues.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::{preview_match, validation_from_path};
    use crate::routing_overrides::{RoutingOverrideRepository, RuleMatcher, RuleOverride};

    #[test]
    fn saving_only_changes_revision_so_candidate_validation_remains_valid() {
        let root = tempfile::tempdir().unwrap();
        let profile = root.path().join("profile.yaml");
        std::fs::write(&profile, "proxies: []\nrules: [MATCH,DIRECT]\n").unwrap();
        let mut repository =
            RoutingOverrideRepository::load(root.path().join("routing-overrides.json")).unwrap();
        let mut candidate = repository.get();
        candidate.rules.push(RuleOverride {
            id: uuid::Uuid::new_v4(),
            name: "Company direct".into(),
            enabled: true,
            matcher: RuleMatcher::Domain("example.com".into()),
            outbound: "builtin:direct".into(),
        });
        let validation = validation_from_path(&profile, &candidate).unwrap();
        assert!(validation.valid);
        assert_eq!(validation.enabled_rule_count, 1);

        let saved = repository
            .update(candidate.revision, candidate.clone())
            .unwrap();
        assert_eq!(saved.revision, candidate.revision + 1);
        assert_eq!(saved.rules, candidate.rules);
        assert_eq!(
            serde_json::to_value(validation).unwrap(),
            serde_json::to_value(validation_from_path(&profile, &saved).unwrap()).unwrap()
        );
    }

    #[test]
    fn preview_handles_exact_and_suffix_domains_without_claiming_geo_results() {
        assert_eq!(
            preview_match(&RuleMatcher::Domain("example.com".into()), "EXAMPLE.COM"),
            Some(true)
        );
        assert_eq!(
            preview_match(
                &RuleMatcher::DomainSuffix("example.com".into()),
                "www.example.com"
            ),
            Some(true)
        );
        assert_eq!(
            preview_match(&RuleMatcher::GeoSite("cn".into()), "example.cn"),
            None
        );
    }
}
