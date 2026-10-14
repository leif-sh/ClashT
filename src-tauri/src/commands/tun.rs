use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Mutex,
};

use clasht_tun_protocol::{ServicePhase, ServiceStatus, PROTOCOL_VERSION};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use uuid::Uuid;

use crate::{
    app_update::{ensure_mutations_allowed, UpdateInstallGuard},
    core::{CoreManager, CoreOwner, CorePhase},
    error::{AppError, CommandError},
    monitoring::MonitoringSupervisor,
    paths::AppPaths,
    profile::{storage::atomic_write, PauseReason, ProfileScheduler, ProfileService},
    proxy::{
        cancel_speed_tests_from_app, replay_selections, DelayJobRegistry, SelectionRepository,
    },
    routing_assets::{active_bundle, ensure_runtime_routing_assets},
    runtime::{NetworkSettingsRepository, RoutingPolicy, RuntimeCoordinator, RuntimeMaterializer},
    security::ControllerSecret,
    system_proxy::{emit_status, SystemProxyService},
    tun::{
        normalize_exclusions, CaptureMode, ProcessDirectRule, ProcessMatcherKind, RuntimeSnapshot,
        TunOrchestrator, TunSettings, TunSettingsRepository, TunTransitionBackend,
        TunTransitionPhase, TunTransitionStatus,
    },
};

const STATUS_CHANGED: &str = "tun://status-changed";

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TunComponentAvailability {
    Ready,
    Running,
    Recovering,
    InstallCorrupt,
    VersionMismatch,
    RepairRequired,
    RoutingAssetsInvalid,
    RoutingAssetsVersionMismatch,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TunUiPhase {
    Disabled,
    Preparing,
    Running,
    Recovering,
    RecoveryRequired,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct TunStatusDto {
    pub(crate) component: TunComponentAvailability,
    pub(crate) phase: TunUiPhase,
    pub(crate) service_version: Option<String>,
    pub(crate) protocol_version: Option<u16>,
    pub(crate) strict_route: bool,
    pub(crate) fallback_to_system_proxy: bool,
    pub(crate) core_owner: CoreOwner,
    pub(crate) last_healthy_at: Option<String>,
    pub(crate) recovery_attempts: u8,
    pub(crate) routing_assets_version: Option<String>,
    pub(crate) exclusion_revision: u64,
    pub(crate) exclusion_cidr_count: usize,
    pub(crate) direct_process_count: usize,
}

#[derive(Debug, Deserialize)]
pub struct EnableTunInput {
    confirmed: bool,
    fallback_to_system_proxy: bool,
    strict_route: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct TunExclusionSettingsDto {
    revision: u64,
    active_in_tun: bool,
    route_exclude_cidrs: Vec<String>,
    process_direct_rules: Vec<ProcessDirectRuleDto>,
    warnings: Vec<&'static str>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ProcessDirectRuleDto {
    id: String,
    enabled: bool,
    kind: ProcessMatcherKind,
    display_value: String,
    revealed: bool,
}

#[derive(Clone, Debug, Deserialize)]
pub struct ApplyTunExclusionsInput {
    revision: u64,
    route_exclude_cidrs: Vec<String>,
    process_direct_rules: Vec<ProcessDirectRuleInput>,
    confirmed: bool,
}

#[derive(Clone, Debug, Deserialize)]
pub struct ProcessDirectRuleInput {
    id: Uuid,
    enabled: bool,
    kind: ProcessMatcherKind,
    value: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct RevealedProcessRuleDto {
    id: String,
    value: String,
}

#[tauri::command]
pub fn get_tun_exclusions(
    repository: tauri::State<'_, Mutex<TunSettingsRepository>>,
) -> Result<TunExclusionSettingsDto, CommandError> {
    let settings = repository
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .get();
    Ok(exclusion_dto(&settings, Vec::new()))
}

#[tauri::command]
pub fn preview_tun_exclusions(
    input: ApplyTunExclusionsInput,
    repository: tauri::State<'_, Mutex<TunSettingsRepository>>,
) -> Result<TunExclusionSettingsDto, CommandError> {
    let old = repository
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .get();
    if old.exclusion_revision != input.revision {
        return Err(AppError::TunExclusionConflict.into());
    }
    let normalized = resolve_exclusions(&old, &input)?;
    let mut preview = old;
    preview.route_exclude_cidrs = normalized.cidrs;
    preview.process_direct_rules = normalized.process_rules;
    Ok(exclusion_dto(&preview, normalized.warnings))
}

#[tauri::command]
pub fn reveal_tun_process_rule(
    id: Uuid,
    repository: tauri::State<'_, Mutex<TunSettingsRepository>>,
) -> Result<RevealedProcessRuleDto, CommandError> {
    let settings = repository
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .get();
    let rule = settings
        .process_direct_rules
        .iter()
        .find(|rule| rule.id == id)
        .ok_or(AppError::TunProcessRuleInvalid)?;
    Ok(RevealedProcessRuleDto {
        id: id.to_string(),
        value: rule.value.clone(),
    })
}

#[tauri::command]
pub async fn apply_tun_exclusions(
    app: AppHandle,
    input: ApplyTunExclusionsInput,
) -> Result<TunExclusionSettingsDto, CommandError> {
    ensure_mutations_allowed(&app)?;
    if !input.confirmed && !input.route_exclude_cidrs.is_empty() {
        return Err(AppError::TunConfirmationRequired.into());
    }
    tauri::async_runtime::spawn_blocking(move || apply_tun_exclusions_from_app(&app, input))
        .await
        .map_err(|_| CommandError::from(AppError::StateUnavailable))?
        .map_err(CommandError::from)
}

fn apply_tun_exclusions_from_app(
    app: &AppHandle,
    input: ApplyTunExclusionsInput,
) -> Result<TunExclusionSettingsDto, AppError> {
    let coordinator = app.state::<Mutex<RuntimeCoordinator>>();
    let _coordinator = coordinator.lock().map_err(|_| AppError::StateUnavailable)?;
    let repository = app.state::<Mutex<TunSettingsRepository>>();
    let old = repository
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .get();
    if old.exclusion_revision != input.revision {
        return Err(AppError::TunExclusionConflict);
    }
    let normalized = resolve_exclusions(&old, &input)?;
    let mut requested = old.clone();
    requested.exclusion_revision = old.exclusion_revision.saturating_add(1);
    requested.route_exclude_cidrs = normalized.cidrs;
    requested.process_direct_rules = normalized.process_rules;

    let transition = app
        .state::<Mutex<TunOrchestrator>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .status();
    match transition.phase {
        TunTransitionPhase::Disabled => {
            let saved = repository
                .lock()
                .map_err(|_| AppError::StateUnavailable)?
                .update(requested)?;
            let _ = app.emit(STATUS_CHANGED, ());
            return Ok(exclusion_dto(&saved, normalized.warnings));
        }
        TunTransitionPhase::Enabled => {}
        _ => return Err(AppError::TunTransitionInProgress),
    }

    let mut backend = AppTunBackend::new(app, None)?;
    backend.requested = requested.clone();
    backend.prepare_tun_candidate()?;
    app.state::<Mutex<CoreManager>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .test_config(app, &backend.tun_candidate)?;
    let active_path = app.state::<AppPaths>().active_config_file();
    let previous_active = std::fs::read(&active_path)?;

    repository
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .update(requested.clone())?;
    let applied = backend.activate_tun_config().and_then(|()| {
        app.state::<Mutex<CoreManager>>()
            .lock()
            .map_err(|_| AppError::StateUnavailable)?
            .reload_active_config()
    });
    if applied.is_err() {
        let settings_rolled_back = repository
            .lock()
            .map_err(|_| AppError::StateUnavailable)?
            .update(old)
            .is_ok();
        let runtime_rolled_back = atomic_write(&active_path, &previous_active)
            .and_then(|()| {
                app.state::<Mutex<CoreManager>>()
                    .lock()
                    .map_err(|_| AppError::StateUnavailable)?
                    .reload_active_config()
            })
            .is_ok();
        if !settings_rolled_back || !runtime_rolled_back {
            app.state::<Mutex<TunOrchestrator>>()
                .lock()
                .map_err(|_| AppError::StateUnavailable)?
                .mark_runtime_recovery_required();
            let _ = app.emit(STATUS_CHANGED, ());
            return Err(AppError::TunExclusionRecoveryRequired);
        }
        return Err(AppError::TunExclusionReloadFailed);
    }
    let _ = app.emit(STATUS_CHANGED, ());
    Ok(exclusion_dto(&requested, normalized.warnings))
}

fn resolve_exclusions(
    old: &TunSettings,
    input: &ApplyTunExclusionsInput,
) -> Result<crate::tun::NormalizedExclusions, AppError> {
    let rules_by_id = old
        .process_direct_rules
        .iter()
        .map(|rule| (rule.id, rule))
        .collect::<HashMap<_, _>>();
    let requested_rules = input
        .process_direct_rules
        .iter()
        .map(|rule| {
            let value = match &rule.value {
                Some(value) => value.clone(),
                None => rules_by_id
                    .get(&rule.id)
                    .filter(|existing| existing.kind == rule.kind)
                    .map(|existing| existing.value.clone())
                    .ok_or(AppError::TunProcessRuleInvalid)?,
            };
            Ok(ProcessDirectRule {
                id: rule.id,
                enabled: rule.enabled,
                kind: rule.kind,
                value,
            })
        })
        .collect::<Result<Vec<_>, AppError>>()?;
    normalize_exclusions(&input.route_exclude_cidrs, &requested_rules)
}

fn exclusion_dto(settings: &TunSettings, warnings: Vec<&'static str>) -> TunExclusionSettingsDto {
    TunExclusionSettingsDto {
        revision: settings.exclusion_revision,
        active_in_tun: settings.capture_mode == CaptureMode::Tun,
        route_exclude_cidrs: settings.route_exclude_cidrs.clone(),
        process_direct_rules: settings
            .process_direct_rules
            .iter()
            .map(|rule| ProcessDirectRuleDto {
                id: rule.id.to_string(),
                enabled: rule.enabled,
                kind: rule.kind,
                display_value: mask_process_value(rule.kind, &rule.value),
                revealed: rule.kind == ProcessMatcherKind::Name,
            })
            .collect(),
        warnings,
    }
}

fn mask_process_value(kind: ProcessMatcherKind, value: &str) -> String {
    if kind == ProcessMatcherKind::Name {
        return value.to_owned();
    }
    let name = value.rsplit(['\\', '/']).next().unwrap_or("application");
    let drive = value.get(..2).unwrap_or("");
    format!("{drive}\\…\\{name}")
}

#[tauri::command]
pub async fn get_tun_status(app: AppHandle) -> Result<TunStatusDto, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let settings = app
            .state::<Mutex<TunSettingsRepository>>()
            .lock()
            .map_err(|_| AppError::StateUnavailable)?
            .get();
        let transition = app
            .state::<Mutex<TunOrchestrator>>()
            .lock()
            .map_err(|_| AppError::StateUnavailable)?
            .status();
        let core = app.state::<Mutex<CoreManager>>();
        let mut core = core.lock().map_err(|_| AppError::StateUnavailable)?;
        let owner = core.owner();
        let service = core.tun_service_status();
        drop(core);
        let routing_version = routing_assets_from_app(&app).ok();
        Ok::<_, AppError>(tun_status_dto(
            settings,
            transition,
            owner,
            service,
            routing_version,
        ))
    })
    .await
    .map_err(|_| CommandError::from(AppError::StateUnavailable))?
    .map_err(Into::into)
}

pub(crate) fn tun_status_dto(
    settings: TunSettings,
    transition: TunTransitionStatus,
    owner: CoreOwner,
    service: Result<ServiceStatus, AppError>,
    routing_assets_version: Option<String>,
) -> TunStatusDto {
    let (component, service_version, protocol_version, recovery_attempts, service_phase) =
        match service {
            Ok(status) if status.protocol_version != PROTOCOL_VERSION => (
                TunComponentAvailability::VersionMismatch,
                Some(status.service_version),
                Some(status.protocol_version),
                status.recovery_attempts,
                Some(status.phase),
            ),
            Ok(status) if status.service_version != env!("CARGO_PKG_VERSION") => (
                TunComponentAvailability::VersionMismatch,
                Some(status.service_version),
                Some(status.protocol_version),
                status.recovery_attempts,
                Some(status.phase),
            ),
            Ok(status)
                if routing_assets_version.as_deref()
                    != Some(status.routing_assets_version.as_str()) =>
            {
                (
                    TunComponentAvailability::RoutingAssetsVersionMismatch,
                    Some(status.service_version),
                    Some(status.protocol_version),
                    status.recovery_attempts,
                    Some(status.phase),
                )
            }
            Ok(status) => {
                let component = match &status.phase {
                    ServicePhase::Running | ServicePhase::Reloading => {
                        TunComponentAvailability::Running
                    }
                    ServicePhase::Recovering => TunComponentAvailability::Recovering,
                    ServicePhase::RecoveryRequired => TunComponentAvailability::RepairRequired,
                    ServicePhase::VersionMismatch => TunComponentAvailability::VersionMismatch,
                    _ => TunComponentAvailability::Ready,
                };
                (
                    component,
                    Some(status.service_version),
                    Some(status.protocol_version),
                    status.recovery_attempts,
                    Some(status.phase),
                )
            }
            Err(AppError::TunServiceProtocolInvalid) => (
                TunComponentAvailability::VersionMismatch,
                None,
                None,
                0,
                None,
            ),
            Err(_) => (
                TunComponentAvailability::InstallCorrupt,
                None,
                None,
                0,
                None,
            ),
        };
    let phase =
        if transition.recovery_required || service_phase == Some(ServicePhase::RecoveryRequired) {
            TunUiPhase::RecoveryRequired
        } else {
            match transition.phase {
                crate::tun::TunTransitionPhase::Enabling
                | crate::tun::TunTransitionPhase::Disabling => TunUiPhase::Preparing,
                crate::tun::TunTransitionPhase::Enabled => match service_phase {
                    Some(ServicePhase::Recovering) => TunUiPhase::Recovering,
                    Some(ServicePhase::Running | ServicePhase::Reloading) => TunUiPhase::Running,
                    _ => TunUiPhase::RecoveryRequired,
                },
                crate::tun::TunTransitionPhase::RecoveryRequired => TunUiPhase::RecoveryRequired,
                crate::tun::TunTransitionPhase::Disabled => TunUiPhase::Disabled,
            }
        };
    let exclusion_revision = settings.exclusion_revision;
    let exclusion_cidr_count = settings.route_exclude_cidrs.len();
    let direct_process_count = settings.process_direct_rules.len();
    TunStatusDto {
        component: if routing_assets_version.is_some() {
            component
        } else {
            TunComponentAvailability::RoutingAssetsInvalid
        },
        phase,
        service_version,
        protocol_version,
        strict_route: settings.strict_route,
        fallback_to_system_proxy: settings.fallback_to_system_proxy,
        core_owner: owner,
        last_healthy_at: None,
        recovery_attempts,
        routing_assets_version,
        exclusion_revision,
        exclusion_cidr_count,
        direct_process_count,
    }
}

pub(crate) fn routing_assets_from_app(app: &AppHandle) -> Result<String, AppError> {
    let paths = app.state::<AppPaths>();
    active_bundle(app, &paths.routing_assets_dir()).map(|(_, bundle)| bundle.version)
}

#[tauri::command]
pub async fn get_tun_transition_status(
    app: AppHandle,
) -> Result<TunTransitionStatus, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let orchestrator = app.state::<Mutex<TunOrchestrator>>();
        let orchestrator = orchestrator
            .lock()
            .map_err(|_| AppError::StateUnavailable)?;
        Ok::<_, AppError>(orchestrator.status())
    })
    .await
    .map_err(|_| CommandError::from(AppError::StateUnavailable))?
    .map_err(Into::into)
}

#[tauri::command]
pub async fn enable_tun(
    app: AppHandle,
    input: EnableTunInput,
) -> Result<TunTransitionStatus, CommandError> {
    if !input.confirmed {
        return Err(AppError::TunConfirmationRequired.into());
    }
    ensure_mutations_allowed(&app)?;
    tauri::async_runtime::spawn_blocking(move || transition_from_app(&app, Some(input)))
        .await
        .map_err(|_| CommandError::from(AppError::StateUnavailable))?
        .map_err(Into::into)
}

#[tauri::command]
pub async fn disable_tun(app: AppHandle) -> Result<TunTransitionStatus, CommandError> {
    ensure_mutations_allowed(&app)?;
    tauri::async_runtime::spawn_blocking(move || transition_from_app(&app, None))
        .await
        .map_err(|_| CommandError::from(AppError::StateUnavailable))?
        .map_err(Into::into)
}

#[tauri::command]
pub async fn repair_tun(app: AppHandle) -> Result<TunTransitionStatus, CommandError> {
    ensure_mutations_allowed(&app)?;
    tauri::async_runtime::spawn_blocking(move || repair_from_app(&app))
        .await
        .map_err(|_| CommandError::from(AppError::StateUnavailable))?
        .map_err(Into::into)
}

fn repair_from_app(app: &AppHandle) -> Result<TunTransitionStatus, AppError> {
    let coordinator = app.state::<Mutex<RuntimeCoordinator>>();
    let _coordinator = coordinator.lock().map_err(|_| AppError::StateUnavailable)?;
    let mut backend = AppTunBackend::new(app, None)?;
    let orchestrator = app.state::<Mutex<TunOrchestrator>>();
    let mut orchestrator = orchestrator
        .lock()
        .map_err(|_| AppError::StateUnavailable)?;
    let result = orchestrator.repair(&mut backend);
    let status = orchestrator.status();
    drop(orchestrator);
    let _ = app.emit(STATUS_CHANGED, &status);
    result
}

fn transition_from_app(
    app: &AppHandle,
    enable: Option<EnableTunInput>,
) -> Result<TunTransitionStatus, AppError> {
    app.state::<UpdateInstallGuard>()
        .ensure_mutations_allowed()?;
    let coordinator = app.state::<Mutex<RuntimeCoordinator>>();
    let _coordinator = coordinator.lock().map_err(|_| AppError::StateUnavailable)?;
    let mut backend = AppTunBackend::new(app, enable.as_ref())?;
    let orchestrator = app.state::<Mutex<TunOrchestrator>>();
    let mut orchestrator = orchestrator
        .lock()
        .map_err(|_| AppError::StateUnavailable)?;
    let result = if enable.is_some() {
        orchestrator.enable(&mut backend)
    } else {
        orchestrator.disable(&mut backend)
    };
    let status = orchestrator.status();
    drop(orchestrator);
    let _ = app.emit(STATUS_CHANGED, &status);
    result
}

pub(crate) fn disable_tun_for_restore(app: &AppHandle) -> Result<TunTransitionStatus, AppError> {
    transition_from_app(app, None)
}

pub(crate) fn restore_persisted_tun_from_app(
    app: &AppHandle,
    settings: &TunSettings,
) -> Result<TunTransitionStatus, AppError> {
    if settings.capture_mode != CaptureMode::Tun || !settings.validate() {
        return Ok(TunTransitionStatus::default());
    }
    routing_assets_from_app(app)?;
    let coordinator = app.state::<Mutex<RuntimeCoordinator>>();
    let _coordinator = coordinator.lock().map_err(|_| AppError::StateUnavailable)?;
    let snapshot = RuntimeSnapshot {
        local_core_was_running: settings.resume_local_core,
        system_proxy_was_intended: settings.resume_system_proxy,
        fallback_to_system_proxy: settings.fallback_to_system_proxy,
    };
    let result = (|| {
        let mut backend = AppTunBackend::new(app, None)?;
        backend.requested = settings.clone();
        backend.prepare_tun_candidate()?;
        app.state::<Mutex<CoreManager>>()
            .lock()
            .map_err(|_| AppError::StateUnavailable)?
            .test_config(app, &backend.tun_candidate)?;
        backend.activate_tun_config()?;
        let core = app.state::<Mutex<CoreManager>>();
        let mut core = core.lock().map_err(|_| AppError::StateUnavailable)?;
        let adopted = core.adopt_or_prepare_service_owner()?;
        if !adopted {
            core.start(app, true)?;
        }
        drop(core);
        replay_runtime_from_app(app)
    })();

    let orchestrator = app.state::<Mutex<TunOrchestrator>>();
    let mut orchestrator = orchestrator
        .lock()
        .map_err(|_| AppError::StateUnavailable)?;
    if result.is_ok() {
        orchestrator.restore_enabled(snapshot);
    } else {
        orchestrator.mark_startup_recovery_required(snapshot);
    }
    let status = orchestrator.status();
    drop(orchestrator);
    let _ = app.emit(STATUS_CHANGED, &status);
    result.map(|()| status)
}

fn replay_runtime_from_app(app: &AppHandle) -> Result<(), AppError> {
    let profiles = app.state::<Mutex<ProfileService>>();
    let selections = app.state::<Mutex<SelectionRepository>>();
    let core = app.state::<Mutex<CoreManager>>();
    let profiles = profiles.lock().map_err(|_| AppError::StateUnavailable)?;
    let mut selections = selections.lock().map_err(|_| AppError::StateUnavailable)?;
    let core = core.lock().map_err(|_| AppError::StateUnavailable)?;
    if let Some(profile_id) = profiles.active_profile_id() {
        replay_selections(&core, &mut selections, profile_id);
    }
    let adapter = core.monitoring_adapter()?;
    drop(core);
    drop(selections);
    drop(profiles);
    app.state::<MonitoringSupervisor>()
        .resume(app.clone(), adapter)?;
    app.emit("proxy://catalog-changed", ())
        .map_err(|_| AppError::StateUnavailable)
}

struct AppTunBackend<'a> {
    app: &'a AppHandle,
    tun_candidate: PathBuf,
    local_candidate: PathBuf,
    requested: TunSettings,
    snapshot: Option<RuntimeSnapshot>,
}

impl<'a> AppTunBackend<'a> {
    fn new(app: &'a AppHandle, input: Option<&EnableTunInput>) -> Result<Self, AppError> {
        let paths = app.state::<AppPaths>();
        let mut requested = app
            .state::<Mutex<TunSettingsRepository>>()
            .lock()
            .map_err(|_| AppError::StateUnavailable)?
            .get();
        if let Some(input) = input {
            requested.capture_mode = CaptureMode::Tun;
            requested.strict_route = input.strict_route;
            requested.fallback_to_system_proxy = input.fallback_to_system_proxy;
        } else {
            requested.capture_mode = CaptureMode::SystemProxy;
        }
        Ok(Self {
            app,
            tun_candidate: paths.runtime.join("tun-candidate.yaml"),
            local_candidate: paths.runtime.join("local-candidate.yaml"),
            requested,
            snapshot: None,
        })
    }

    fn prepare_candidate(&self, settings: &TunSettings, path: &Path) -> Result<(), AppError> {
        let profiles = self.app.state::<Mutex<ProfileService>>();
        let profiles = profiles.lock().map_err(|_| AppError::StateUnavailable)?;
        let profile_id = profiles
            .active_profile_id()
            .ok_or(AppError::ProfileRequired)?;
        let generated = profiles.generated_config_path(profile_id)?;
        drop(profiles);
        let network = self
            .app
            .state::<Mutex<NetworkSettingsRepository>>()
            .lock()
            .map_err(|_| AppError::StateUnavailable)?
            .get();
        if network.routing_policy == RoutingPolicy::Smart {
            ensure_runtime_routing_assets(self.app, &self.app.state::<AppPaths>().runtime)?;
        }
        let secret = self.app.state::<ControllerSecret>();
        let routing_overrides = self
            .app
            .state::<Mutex<crate::routing_overrides::RoutingOverrideRepository>>()
            .lock()
            .map_err(|_| AppError::StateUnavailable)?
            .get();
        RuntimeMaterializer::materialize_with_overrides_and_chains(
            &generated,
            path,
            &network,
            settings,
            secret.value(),
            &routing_overrides,
            Some(profile_id),
            &self
                .app
                .state::<Mutex<crate::proxy::ChainRepository>>()
                .lock()
                .map_err(|_| AppError::StateUnavailable)?
                .definitions(),
        )
    }

    fn activate(&self, candidate: &Path) -> Result<(), AppError> {
        let bytes = std::fs::read(candidate)?;
        atomic_write(&self.app.state::<AppPaths>().active_config_file(), &bytes)
    }

    fn stop_core_preserving_proxy_intent(&self) -> Result<(), AppError> {
        let status = self
            .app
            .state::<Mutex<CoreManager>>()
            .lock()
            .map_err(|_| AppError::StateUnavailable)?
            .stop()?;
        self.app
            .state::<MonitoringSupervisor>()
            .mark_unavailable(self.app);
        self.app
            .emit("core://status-changed", &status)
            .map_err(|_| AppError::StateUnavailable)
    }

    fn start_core_without_proxy(&self) -> Result<(), AppError> {
        let status = self
            .app
            .state::<Mutex<CoreManager>>()
            .lock()
            .map_err(|_| AppError::StateUnavailable)?
            .start(self.app, true)?;
        self.app
            .emit("core://status-changed", &status)
            .map_err(|_| AppError::StateUnavailable)
    }
}

impl TunTransitionBackend for AppTunBackend<'_> {
    fn preflight_enable(&mut self) -> Result<RuntimeSnapshot, AppError> {
        let routing_version = routing_assets_from_app(self.app)?;
        let core = self.app.state::<Mutex<CoreManager>>();
        let mut core = core.lock().map_err(|_| AppError::StateUnavailable)?;
        if core.tun_service_status()?.routing_assets_version != routing_version {
            return Err(AppError::RoutingAssetsVersionMismatch);
        }
        let status = core.status();
        if status.owner != CoreOwner::Local
            || !matches!(status.phase, CorePhase::Stopped | CorePhase::Running)
        {
            return Err(AppError::CoreOwnerConflict);
        }
        let system_proxy = self.app.state::<Mutex<SystemProxyService>>();
        let system_proxy = system_proxy
            .lock()
            .map_err(|_| AppError::StateUnavailable)?;
        system_proxy.status()?;
        let snapshot = RuntimeSnapshot {
            local_core_was_running: core.is_running(),
            system_proxy_was_intended: system_proxy.intended_enabled(),
            fallback_to_system_proxy: self.requested.fallback_to_system_proxy,
        };
        self.snapshot = Some(snapshot);
        Ok(snapshot)
    }

    fn preflight_disable(&mut self) -> Result<(), AppError> {
        let core = self.app.state::<Mutex<CoreManager>>();
        let core = core.lock().map_err(|_| AppError::StateUnavailable)?;
        if core.owner() != CoreOwner::Service || !core.is_running() {
            return Err(AppError::TunRecoveryRequired);
        }
        Ok(())
    }

    fn prepare_tun_candidate(&mut self) -> Result<(), AppError> {
        self.prepare_candidate(&self.requested, &self.tun_candidate)
    }

    fn prepare_local_candidate(&mut self) -> Result<(), AppError> {
        let mut settings = self.requested.clone();
        settings.capture_mode = CaptureMode::SystemProxy;
        self.prepare_candidate(&settings, &self.local_candidate)
    }

    fn pause_background(&mut self) -> Result<(), AppError> {
        self.app
            .state::<ProfileScheduler>()
            .pause(PauseReason::TunTransition);
        self.app
            .state::<MonitoringSupervisor>()
            .mark_unavailable(self.app);
        Ok(())
    }

    fn resume_background(&mut self) -> Result<(), AppError> {
        self.app
            .state::<ProfileScheduler>()
            .resume(PauseReason::TunTransition);
        Ok(())
    }

    fn cancel_conflicting_work(&mut self) -> Result<(), AppError> {
        self.app
            .state::<Mutex<DelayJobRegistry>>()
            .lock()
            .map_err(|_| AppError::StateUnavailable)?
            .cancel_all();
        cancel_speed_tests_from_app(self.app)?;
        Ok(())
    }

    fn restore_system_proxy(&mut self) -> Result<(), AppError> {
        let status = self
            .app
            .state::<Mutex<SystemProxyService>>()
            .lock()
            .map_err(|_| AppError::StateUnavailable)?
            .restore_for_lifecycle(true)?;
        emit_status(self.app, &status)
    }

    fn stop_local_core(&mut self) -> Result<(), AppError> {
        self.stop_core_preserving_proxy_intent()
    }

    fn activate_tun_config(&mut self) -> Result<(), AppError> {
        self.activate(&self.tun_candidate)
    }

    fn activate_local_config(&mut self) -> Result<(), AppError> {
        if !self.local_candidate.is_file() {
            self.prepare_local_candidate()?;
        }
        self.activate(&self.local_candidate)
    }

    fn claim_service_owner(&mut self) -> Result<(), AppError> {
        self.app
            .state::<Mutex<CoreManager>>()
            .lock()
            .map_err(|_| AppError::StateUnavailable)?
            .set_owner(CoreOwner::Service)
            .map(|_| ())
    }

    fn release_service_owner(&mut self) -> Result<(), AppError> {
        self.app
            .state::<Mutex<CoreManager>>()
            .lock()
            .map_err(|_| AppError::StateUnavailable)?
            .set_owner(CoreOwner::Local)
            .map(|_| ())
    }

    fn start_service_core(&mut self) -> Result<(), AppError> {
        self.start_core_without_proxy()
    }

    fn stop_service_core(&mut self) -> Result<(), AppError> {
        self.stop_core_preserving_proxy_intent()
    }

    fn repair_network_state(&mut self) -> Result<(), AppError> {
        let status = self
            .app
            .state::<Mutex<CoreManager>>()
            .lock()
            .map_err(|_| AppError::StateUnavailable)?
            .repair_tun_network_state()?;
        self.app
            .emit("core://status-changed", &status)
            .map_err(|_| AppError::StateUnavailable)
    }

    fn start_local_core(&mut self) -> Result<(), AppError> {
        self.start_core_without_proxy()
    }

    fn replay_runtime(&mut self) -> Result<(), AppError> {
        replay_runtime_from_app(self.app)
    }

    fn restore_system_proxy_intent(&mut self) -> Result<(), AppError> {
        let bypass = self
            .app
            .state::<Mutex<NetworkSettingsRepository>>()
            .lock()
            .map_err(|_| AppError::StateUnavailable)?
            .get()
            .bypass;
        let should_enable = self
            .snapshot
            .map_or(self.requested.resume_system_proxy, |snapshot| {
                snapshot.system_proxy_was_intended || snapshot.fallback_to_system_proxy
            });
        let service = self.app.state::<Mutex<SystemProxyService>>();
        let mut service = service.lock().map_err(|_| AppError::StateUnavailable)?;
        let status = if should_enable {
            service.enable(&bypass)?
        } else {
            service.status()?
        };
        emit_status(self.app, &status)
    }

    fn persist_enabled_intent(&mut self, enabled: bool) -> Result<(), AppError> {
        let mut settings = self.requested.clone();
        settings.capture_mode = if enabled {
            CaptureMode::Tun
        } else {
            CaptureMode::SystemProxy
        };
        if enabled {
            let snapshot = self.snapshot.ok_or(AppError::TunRecoveryRequired)?;
            settings.resume_local_core = snapshot.local_core_was_running;
            settings.resume_system_proxy = snapshot.system_proxy_was_intended;
        } else {
            settings.resume_local_core = false;
            settings.resume_system_proxy = false;
        }
        self.app
            .state::<Mutex<TunSettingsRepository>>()
            .lock()
            .map_err(|_| AppError::StateUnavailable)?
            .update(settings)
            .map(|_| ())
    }
}

impl Drop for AppTunBackend<'_> {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.tun_candidate);
        let _ = std::fs::remove_file(&self.local_candidate);
    }
}

#[cfg(test)]
mod tests {
    use clasht_tun_protocol::{ServicePhase, ServiceStatus, PROTOCOL_VERSION};

    use super::{tun_status_dto, TunComponentAvailability, TunUiPhase};
    use crate::{
        core::CoreOwner,
        error::AppError,
        tun::{TunOrchestrator, TunSettings},
    };

    fn service(phase: ServicePhase, attempts: u8) -> ServiceStatus {
        ServiceStatus {
            protocol_version: PROTOCOL_VERSION,
            service_version: env!("CARGO_PKG_VERSION").into(),
            core_version: "1.19.30".into(),
            routing_assets_version: "2026-08-06.0728".into(),
            phase,
            active_lease: None,
            recovery_attempts: attempts,
        }
    }

    #[test]
    fn unavailable_component_is_reported_without_hiding_safe_settings() {
        let settings = TunSettings {
            strict_route: true,
            fallback_to_system_proxy: false,
            ..TunSettings::default()
        };
        let status = tun_status_dto(
            settings,
            TunOrchestrator::default().status(),
            CoreOwner::Local,
            Err(AppError::TunServiceUnavailable),
            Some("2026-08-06.0728".into()),
        );
        assert_eq!(status.component, TunComponentAvailability::InstallCorrupt);
        assert_eq!(status.phase, TunUiPhase::Disabled);
        assert!(status.strict_route);
        assert!(!status.fallback_to_system_proxy);
    }

    #[test]
    fn service_recovery_is_exposed_with_attempt_count() {
        let mut transition = TunOrchestrator::default();
        transition.restore_enabled(crate::tun::RuntimeSnapshot {
            local_core_was_running: true,
            system_proxy_was_intended: true,
            fallback_to_system_proxy: true,
        });
        let status = tun_status_dto(
            TunSettings::default(),
            transition.status(),
            CoreOwner::Service,
            Ok(service(ServicePhase::Recovering, 2)),
            Some("2026-08-06.0728".into()),
        );
        assert_eq!(status.component, TunComponentAvailability::Recovering);
        assert_eq!(status.phase, TunUiPhase::Recovering);
        assert_eq!(status.recovery_attempts, 2);
        assert_eq!(status.core_owner, CoreOwner::Service);
    }

    #[test]
    fn mismatched_service_version_never_looks_ready() {
        let mut service = service(ServicePhase::Stopped, 0);
        service.service_version = "0.0.0".into();
        let status = tun_status_dto(
            TunSettings::default(),
            TunOrchestrator::default().status(),
            CoreOwner::Local,
            Ok(service),
            Some("2026-08-06.0728".into()),
        );
        assert_eq!(status.component, TunComponentAvailability::VersionMismatch);
    }

    #[test]
    fn invalid_routing_assets_never_look_ready() {
        let status = tun_status_dto(
            TunSettings::default(),
            TunOrchestrator::default().status(),
            CoreOwner::Local,
            Ok(service(ServicePhase::Stopped, 0)),
            None,
        );
        assert_eq!(
            status.component,
            TunComponentAvailability::RoutingAssetsInvalid
        );
        assert!(status.routing_assets_version.is_none());
    }
}
