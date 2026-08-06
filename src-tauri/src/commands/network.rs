use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::{
    app_update::ensure_mutations_allowed,
    commands::core::{run_with_coordinator_held, CoreOperation},
    core::{CoreManager, CoreOwner, CorePhase},
    error::{AppError, CommandError},
    paths::AppPaths,
    profile::ProfileService,
    proxy::{replay_selections, DelayJobRegistry, SelectionRepository},
    routing_assets::ensure_runtime_routing_assets,
    runtime::{
        NetworkSettings, NetworkSettingsRepository, RoutingPolicy, RuntimeCoordinator,
        RuntimeMaterializer,
    },
    security::ControllerSecret,
    system_proxy::{emit_status, SystemProxyService, SystemProxyStatus},
    tun::{TunOrchestrator, TunTransitionPhase, TunTransitionStatus},
};

const SETTINGS_CHANGED: &str = "network://settings-changed";
const ROUTING_POLICY_CHANGED: &str = "network://routing-policy-changed";

#[derive(Clone, Debug, Serialize)]
pub struct NetworkSettingsDto {
    routing_policy: &'static str,
    effective_core_mode: &'static str,
    global_proxy_available: bool,
    allow_lan: bool,
    bypass: Vec<String>,
    system_proxy: SystemProxyStatus,
}

#[derive(Debug, Deserialize)]
pub struct SetRoutingPolicyInput {
    pub(crate) routing_policy: String,
}

#[derive(Debug, Deserialize)]
pub struct SetAllowLanInput {
    allow_lan: bool,
    confirmed: bool,
}

#[derive(Debug, Deserialize)]
pub struct UpdateProxyBypassInput {
    bypass: Vec<String>,
}

#[tauri::command(async)]
pub fn get_network_status(
    app: AppHandle,
    repository: State<'_, Mutex<NetworkSettingsRepository>>,
    system_proxy: State<'_, Mutex<SystemProxyService>>,
    coordinator: State<'_, Mutex<RuntimeCoordinator>>,
) -> Result<NetworkSettingsDto, CommandError> {
    let _coordinator = coordinator.lock().map_err(|_| AppError::StateUnavailable)?;
    let settings = repository
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .get();
    let proxy_status = system_proxy
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .reconcile()?;
    Ok(dto(&settings, proxy_status, global_proxy_available(&app)))
}

#[tauri::command]
pub async fn enable_system_proxy(app: AppHandle) -> Result<SystemProxyStatus, CommandError> {
    ensure_mutations_allowed(&app)?;
    tauri::async_runtime::spawn_blocking(move || enable_system_proxy_from_app(&app))
        .await
        .map_err(|_| CommandError::from(AppError::StateUnavailable))?
        .map_err(Into::into)
}

pub(crate) fn enable_system_proxy_from_app(app: &AppHandle) -> Result<SystemProxyStatus, AppError> {
    let core = app.state::<Mutex<CoreManager>>();
    let settings = app.state::<Mutex<NetworkSettingsRepository>>();
    let service = app.state::<Mutex<SystemProxyService>>();
    let coordinator = app.state::<Mutex<RuntimeCoordinator>>();
    let tun = app.state::<Mutex<TunOrchestrator>>();
    let _coordinator = coordinator.lock().map_err(|_| AppError::StateUnavailable)?;
    let tun_status = tun.lock().map_err(|_| AppError::StateUnavailable)?.status();
    let core_status = core
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .status();
    ensure_system_proxy_compatible(&tun_status, core_status.owner)?;
    let phase = core_status.phase;
    if phase == CorePhase::Stopped {
        run_with_coordinator_held(app, CoreOperation::Start)?;
    } else if phase != CorePhase::Running {
        return Err(AppError::SystemProxyCoreUnavailable);
    }
    let status = {
        let bypass = settings
            .lock()
            .map_err(|_| AppError::StateUnavailable)?
            .get()
            .bypass;
        let core = core.lock().map_err(|_| AppError::StateUnavailable)?;
        if !core.is_running() {
            return Err(AppError::SystemProxyCoreUnavailable);
        }
        let status = service
            .lock()
            .map_err(|_| AppError::StateUnavailable)?
            .enable(&bypass)?;
        if !core.is_running() {
            return Err(AppError::SystemProxyCoreUnavailable);
        }
        status
    };
    emit_status(app, &status)?;
    Ok(status)
}

fn ensure_system_proxy_compatible(
    tun_status: &TunTransitionStatus,
    core_owner: CoreOwner,
) -> Result<(), AppError> {
    if tun_status.phase != TunTransitionPhase::Disabled || core_owner != CoreOwner::Local {
        return Err(AppError::TunSystemProxyConflict);
    }
    Ok(())
}

#[tauri::command]
pub async fn disable_system_proxy(app: AppHandle) -> Result<SystemProxyStatus, CommandError> {
    ensure_mutations_allowed(&app)?;
    tauri::async_runtime::spawn_blocking(move || disable_system_proxy_from_app(&app))
        .await
        .map_err(|_| CommandError::from(AppError::StateUnavailable))?
        .map_err(Into::into)
}

pub(crate) fn disable_system_proxy_from_app(
    app: &AppHandle,
) -> Result<SystemProxyStatus, AppError> {
    let service = app.state::<Mutex<SystemProxyService>>();
    let coordinator = app.state::<Mutex<RuntimeCoordinator>>();
    let status = {
        let _coordinator = coordinator.lock().map_err(|_| AppError::StateUnavailable)?;
        service
            .lock()
            .map_err(|_| AppError::StateUnavailable)?
            .disable()?
    };
    emit_status(app, &status)?;
    Ok(status)
}

#[tauri::command(async)]
pub fn update_proxy_bypass(
    app: AppHandle,
    input: UpdateProxyBypassInput,
    settings: State<'_, Mutex<NetworkSettingsRepository>>,
    service: State<'_, Mutex<SystemProxyService>>,
    coordinator: State<'_, Mutex<RuntimeCoordinator>>,
) -> Result<NetworkSettingsDto, CommandError> {
    ensure_mutations_allowed(&app)?;
    let (next, status) = {
        let _coordinator = coordinator.lock().map_err(|_| AppError::StateUnavailable)?;
        let mut settings = settings.lock().map_err(|_| AppError::StateUnavailable)?;
        let previous = settings.get();
        let mut next = previous.clone();
        next.set_bypass(input.bypass)?;
        let mut service = service.lock().map_err(|_| AppError::StateUnavailable)?;
        let status = service.status()?;
        let managed = status.state == crate::system_proxy::SystemProxyState::Managed;
        let status = if managed {
            service.update_bypass(&next.bypass)?
        } else {
            status
        };
        if let Err(error) = settings.update(next.clone()) {
            if managed && service.update_bypass(&previous.bypass).is_err() {
                return Err(AppError::SystemProxyRestoreFailed.into());
            }
            return Err(error.into());
        }
        (next, status)
    };
    let result = dto(&next, status.clone(), global_proxy_available(&app));
    app.emit(SETTINGS_CHANGED, &result)
        .map_err(|_| AppError::StateUnavailable)?;
    emit_status(&app, &status)?;
    Ok(result)
}

#[tauri::command]
pub async fn set_routing_policy(
    app: AppHandle,
    input: SetRoutingPolicyInput,
) -> Result<NetworkSettingsDto, CommandError> {
    ensure_mutations_allowed(&app)?;
    let policy = match input.routing_policy.as_str() {
        "smart" => RoutingPolicy::Smart,
        "follow_profile" => RoutingPolicy::FollowProfile,
        "global_proxy" => RoutingPolicy::GlobalProxy,
        "direct" => RoutingPolicy::Direct,
        _ => return Err(AppError::InvalidRoutingPolicy.into()),
    };
    apply(
        app,
        move |settings| settings.routing_policy = policy,
        ROUTING_POLICY_CHANGED,
    )
    .await
}

#[tauri::command]
pub async fn set_allow_lan(
    app: AppHandle,
    input: SetAllowLanInput,
) -> Result<NetworkSettingsDto, CommandError> {
    ensure_mutations_allowed(&app)?;
    if input.allow_lan && !input.confirmed {
        return Err(AppError::LanConfirmationRequired.into());
    }
    apply(
        app,
        move |settings| settings.allow_lan = input.allow_lan,
        SETTINGS_CHANGED,
    )
    .await
}

async fn apply<F>(
    app: AppHandle,
    change: F,
    event: &'static str,
) -> Result<NetworkSettingsDto, CommandError>
where
    F: FnOnce(&mut NetworkSettings) + Send + 'static,
{
    let event_app = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let coordinator_state = app.state::<Mutex<RuntimeCoordinator>>();
        let _coordinator = coordinator_state
            .lock()
            .map_err(|_| AppError::StateUnavailable)?;
        let paths = app.state::<AppPaths>();
        let secret = app.state::<ControllerSecret>();
        let delay_jobs_state = app.state::<Mutex<DelayJobRegistry>>();
        let settings_state = app.state::<Mutex<NetworkSettingsRepository>>();
        let selections_state = app.state::<Mutex<SelectionRepository>>();
        let profiles_state = app.state::<Mutex<ProfileService>>();
        let core_state = app.state::<Mutex<CoreManager>>();
        let mut delay_jobs = delay_jobs_state
            .lock()
            .map_err(|_| AppError::StateUnavailable)?;
        delay_jobs.cancel_all();
        let mut settings_repository = settings_state
            .lock()
            .map_err(|_| AppError::StateUnavailable)?;
        let mut selections = selections_state
            .lock()
            .map_err(|_| AppError::StateUnavailable)?;
        let mut profiles = profiles_state
            .lock()
            .map_err(|_| AppError::StateUnavailable)?;
        drop(delay_jobs);
        let mut core = core_state.lock().map_err(|_| AppError::StateUnavailable)?;

        let id = profiles
            .active_profile_id()
            .ok_or(AppError::ProfileRequired)?;
        let generated = profiles.generated_config_path(id)?;
        let mut next = settings_repository.get();
        change(&mut next);
        if !next.validate() {
            return Err(AppError::InvalidNetworkSettings);
        }
        let global_proxy_available = profile_supports_global_proxy(&generated)?;
        if next.routing_policy == RoutingPolicy::GlobalProxy && !global_proxy_available {
            return Err(AppError::GlobalProxyUnavailable);
        }
        if next.routing_policy == RoutingPolicy::Smart {
            ensure_runtime_routing_assets(&app, &paths.runtime)?;
        }
        let candidate = paths.runtime.join("candidate-active.yaml");
        let tun_settings = app
            .state::<Mutex<crate::tun::TunSettingsRepository>>()
            .lock()
            .map_err(|_| AppError::StateUnavailable)?
            .get();
        RuntimeMaterializer::materialize(
            &generated,
            &candidate,
            &next,
            &tun_settings,
            secret.value(),
        )?;
        core.test_config(&app, &candidate)?;
        profiles.apply_active_runtime_candidate(
            id,
            &candidate,
            &paths.active_config_file(),
            &paths.previous_active_config_file(),
            &mut *core,
            || settings_repository.update(next.clone()).map(|_| ()),
        )?;
        if core.is_running() {
            replay_selections(&core, &mut selections, id);
        }
        let proxy_status = app
            .state::<Mutex<SystemProxyService>>()
            .lock()
            .map_err(|_| AppError::StateUnavailable)?
            .status()?;
        Ok::<_, AppError>(dto(&next, proxy_status, global_proxy_available))
    })
    .await
    .map_err(|_| CommandError::from(AppError::StateUnavailable))??;

    event_app
        .emit(event, &result)
        .map_err(|_| AppError::StateUnavailable)?;
    Ok(result)
}

fn dto(
    settings: &NetworkSettings,
    system_proxy: SystemProxyStatus,
    global_proxy_available: bool,
) -> NetworkSettingsDto {
    NetworkSettingsDto {
        routing_policy: match settings.routing_policy {
            RoutingPolicy::Smart => "smart",
            RoutingPolicy::FollowProfile => "follow_profile",
            RoutingPolicy::GlobalProxy => "global_proxy",
            RoutingPolicy::Direct => "direct",
        },
        effective_core_mode: match settings.routing_policy.mihomo_mode() {
            crate::proxy::RuntimeMode::Rule => "rule",
            crate::proxy::RuntimeMode::Global => "global",
            crate::proxy::RuntimeMode::Direct => "direct",
        },
        global_proxy_available,
        allow_lan: settings.allow_lan,
        bypass: settings.bypass.clone(),
        system_proxy,
    }
}

fn global_proxy_available(app: &AppHandle) -> bool {
    let profiles = app.state::<Mutex<ProfileService>>();
    let Ok(profiles) = profiles.lock() else {
        return false;
    };
    let Some(id) = profiles.active_profile_id() else {
        return false;
    };
    profiles
        .generated_config_path(id)
        .ok()
        .and_then(|path| profile_supports_global_proxy(&path).ok())
        .unwrap_or(false)
}

fn profile_supports_global_proxy(path: &std::path::Path) -> Result<bool, AppError> {
    let bytes = std::fs::read(path).map_err(AppError::FileAccess)?;
    let root: serde_yaml_ng::Value =
        serde_yaml_ng::from_slice(&bytes).map_err(|_| AppError::InvalidProfileYaml)?;
    let proxies = root
        .get("proxies")
        .and_then(serde_yaml_ng::Value::as_sequence)
        .is_some_and(|items| !items.is_empty());
    let providers = root
        .get("proxy-providers")
        .and_then(serde_yaml_ng::Value::as_mapping)
        .is_some_and(|items| !items.is_empty());
    Ok(proxies || providers)
}

#[cfg(test)]
mod tests {
    use super::{dto, ensure_system_proxy_compatible};
    use crate::{
        core::CoreOwner,
        error::AppError,
        runtime::{NetworkSettings, RoutingPolicy},
        system_proxy::{SystemProxyState, SystemProxyStatus},
        tun::{TunTransitionPhase, TunTransitionStatus},
    };

    #[test]
    fn network_dto_uses_stable_routing_values() {
        let settings = NetworkSettings {
            routing_policy: RoutingPolicy::Direct,
            ..NetworkSettings::default()
        };
        let value = serde_json::to_value(dto(
            &settings,
            SystemProxyStatus {
                state: SystemProxyState::Disabled,
                enabled: false,
            },
            false,
        ))
        .unwrap();
        assert_eq!(value["routing_policy"], "direct");
        assert_eq!(value["effective_core_mode"], "direct");
        assert_eq!(value["allow_lan"], false);
    }

    #[test]
    fn system_proxy_is_rejected_for_every_tun_owned_or_transitioning_state() {
        let disabled = TunTransitionStatus::default();
        assert!(ensure_system_proxy_compatible(&disabled, CoreOwner::Local).is_ok());
        assert!(matches!(
            ensure_system_proxy_compatible(&disabled, CoreOwner::Service),
            Err(AppError::TunSystemProxyConflict)
        ));

        for phase in [
            TunTransitionPhase::Enabling,
            TunTransitionPhase::Enabled,
            TunTransitionPhase::Disabling,
            TunTransitionPhase::RecoveryRequired,
        ] {
            let status = TunTransitionStatus {
                phase,
                enabled_intent: phase == TunTransitionPhase::Enabled,
                recovery_required: phase == TunTransitionPhase::RecoveryRequired,
            };
            assert!(matches!(
                ensure_system_proxy_compatible(&status, CoreOwner::Local),
                Err(AppError::TunSystemProxyConflict)
            ));
        }
    }
}
