use std::{
    path::{Path, PathBuf},
    sync::Mutex,
};

use serde::Deserialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::{
    app_update::{ensure_mutations_allowed, UpdateInstallGuard},
    core::{CoreManager, CoreOwner, CorePhase},
    error::{AppError, CommandError},
    monitoring::MonitoringSupervisor,
    paths::AppPaths,
    profile::{storage::atomic_write, PauseReason, ProfileScheduler, ProfileService},
    proxy::{replay_selections, DelayJobRegistry, SelectionRepository},
    runtime::{NetworkSettingsRepository, RuntimeCoordinator, RuntimeMaterializer},
    security::ControllerSecret,
    system_proxy::{emit_status, SystemProxyService},
    tun::{
        CaptureMode, RuntimeSnapshot, TunOrchestrator, TunSettings, TunSettingsRepository,
        TunTransitionBackend, TunTransitionStatus,
    },
};

const STATUS_CHANGED: &str = "tun://status-changed";

#[derive(Debug, Deserialize)]
pub struct EnableTunInput {
    confirmed: bool,
    fallback_to_system_proxy: bool,
    strict_route: bool,
}

#[tauri::command]
pub fn get_tun_transition_status(
    orchestrator: State<'_, Mutex<TunOrchestrator>>,
) -> Result<TunTransitionStatus, CommandError> {
    let orchestrator = orchestrator
        .lock()
        .map_err(|_| AppError::StateUnavailable)?;
    Ok(orchestrator.status())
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

pub(crate) fn restore_persisted_tun_from_app(
    app: &AppHandle,
    settings: &TunSettings,
) -> Result<TunTransitionStatus, AppError> {
    if settings.capture_mode != CaptureMode::Tun || !settings.validate() {
        return Ok(TunTransitionStatus::default());
    }
    let coordinator = app.state::<Mutex<RuntimeCoordinator>>();
    let _coordinator = coordinator.lock().map_err(|_| AppError::StateUnavailable)?;
    let snapshot = RuntimeSnapshot {
        local_core_was_running: settings.resume_local_core,
        system_proxy_was_intended: settings.resume_system_proxy,
        fallback_to_system_proxy: settings.fallback_to_system_proxy,
    };
    let result = (|| {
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
        orchestrator.mark_startup_recovery_required();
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
        let secret = self.app.state::<ControllerSecret>();
        RuntimeMaterializer::materialize(&generated, path, &network, settings, secret.value())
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
        let core = self.app.state::<Mutex<CoreManager>>();
        let core = core.lock().map_err(|_| AppError::StateUnavailable)?;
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
                snapshot.system_proxy_was_intended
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
