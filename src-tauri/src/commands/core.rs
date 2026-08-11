use std::sync::Mutex;

use tauri::{AppHandle, Emitter, Manager};

use crate::{
    app_update::ensure_mutations_allowed,
    core::{CoreManager, CoreOwner, CoreStatus},
    error::{AppError, CommandError},
    monitoring::MonitoringSupervisor,
    profile::ProfileService,
    proxy::{
        cancel_speed_tests_from_app, replay_selections, DelayJobRegistry, SelectionRepository,
    },
    runtime::{NetworkSettingsRepository, RuntimeCoordinator},
    system_proxy::{emit_status, SystemProxyService},
};

const CORE_STATUS_CHANGED: &str = "core://status-changed";

fn should_stop_core_on_app_exit(owner: CoreOwner) -> bool {
    owner == CoreOwner::Local
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum CoreOperation {
    Start,
    Stop,
    Restart,
    AppExit,
}

#[tauri::command]
pub async fn get_core_status(app: AppHandle) -> Result<CoreStatus, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let manager = app.state::<Mutex<CoreManager>>();
        let manager = manager.lock().map_err(|_| AppError::StateUnavailable)?;
        Ok::<_, AppError>(manager.status())
    })
    .await
    .map_err(|_| CommandError::from(AppError::StateUnavailable))?
    .map_err(Into::into)
}

#[tauri::command]
pub async fn start_core(app: AppHandle) -> Result<CoreStatus, CommandError> {
    ensure_mutations_allowed(&app)?;
    ensure_local_owner(&app)?;
    run_async(app, CoreOperation::Start).await
}

#[tauri::command]
pub async fn stop_core(app: AppHandle) -> Result<CoreStatus, CommandError> {
    ensure_mutations_allowed(&app)?;
    ensure_local_owner(&app)?;
    run_async(app, CoreOperation::Stop).await
}

#[tauri::command]
pub async fn restart_core(app: AppHandle) -> Result<CoreStatus, CommandError> {
    ensure_mutations_allowed(&app)?;
    ensure_local_owner(&app)?;
    run_async(app, CoreOperation::Restart).await
}

fn ensure_local_owner(app: &AppHandle) -> Result<(), CommandError> {
    let manager = app.state::<Mutex<CoreManager>>();
    let manager = manager.lock().map_err(|_| AppError::StateUnavailable)?;
    if manager.owner() == CoreOwner::Service {
        Err(AppError::TunTransitionInProgress.into())
    } else {
        Ok(())
    }
}

async fn run_async(app: AppHandle, operation: CoreOperation) -> Result<CoreStatus, CommandError> {
    tauri::async_runtime::spawn_blocking(move || run_from_app(&app, operation))
        .await
        .map_err(|_| CommandError::from(AppError::StateUnavailable))?
        .map_err(Into::into)
}

pub(crate) fn run_from_app(
    app: &AppHandle,
    operation: CoreOperation,
) -> Result<CoreStatus, AppError> {
    let coordinator = app.state::<Mutex<RuntimeCoordinator>>();
    let _coordinator = coordinator.lock().map_err(|_| AppError::StateUnavailable)?;
    run_with_coordinator_held(app, operation)
}

// Callers must hold RuntimeCoordinator for the whole operation. Keeping the lock acquisition in
// one outer layer lets compound network/TUN transactions use the same global mutation boundary.
pub(crate) fn run_with_coordinator_held(
    app: &AppHandle,
    operation: CoreOperation,
) -> Result<CoreStatus, AppError> {
    let delay_jobs = app.state::<Mutex<DelayJobRegistry>>();
    let network_settings = app.state::<Mutex<NetworkSettingsRepository>>();
    let selections = app.state::<Mutex<SelectionRepository>>();
    let profiles = app.state::<Mutex<ProfileService>>();
    let manager = app.state::<Mutex<CoreManager>>();
    let system_proxy = app.state::<Mutex<SystemProxyService>>();
    let (status, proxy_status, monitoring_adapter) = {
        let mut delay_jobs = delay_jobs.lock().map_err(|_| AppError::StateUnavailable)?;
        if matches!(
            operation,
            CoreOperation::Stop | CoreOperation::Restart | CoreOperation::AppExit
        ) {
            delay_jobs.cancel_all();
            cancel_speed_tests_from_app(app)?;
        }
        let network_settings = network_settings
            .lock()
            .map_err(|_| AppError::StateUnavailable)?
            .get();
        let mut selections = selections.lock().map_err(|_| AppError::StateUnavailable)?;
        let profiles = profiles.lock().map_err(|_| AppError::StateUnavailable)?;
        drop(delay_jobs);
        let mut manager = manager.lock().map_err(|_| AppError::StateUnavailable)?;
        let mut system_proxy = system_proxy
            .lock()
            .map_err(|_| AppError::StateUnavailable)?;
        if matches!(
            operation,
            CoreOperation::Stop | CoreOperation::Restart | CoreOperation::AppExit
        ) {
            system_proxy.restore_for_lifecycle(operation == CoreOperation::Restart)?;
        }
        let status = match operation {
            CoreOperation::Start => manager.start(app, true)?,
            CoreOperation::Stop => manager.stop()?,
            CoreOperation::Restart => manager.restart(app, true)?,
            CoreOperation::AppExit if !should_stop_core_on_app_exit(manager.owner()) => {
                manager.status()
            }
            CoreOperation::AppExit => match manager.stop() {
                Ok(status) => status,
                Err(AppError::CoreAlreadyStopped) => manager.status(),
                Err(error) => return Err(error),
            },
        };
        if operation != CoreOperation::AppExit && manager.is_running() {
            if let Some(profile_id) = profiles.active_profile_id() {
                replay_selections(&manager, &mut selections, profile_id);
            }
        }
        let proxy_status = if manager.owner() == CoreOwner::Local
            && matches!(operation, CoreOperation::Start | CoreOperation::Restart)
        {
            system_proxy
                .reenable_if_intended(&network_settings.bypass)
                .or_else(|_| system_proxy.status())?
        } else {
            system_proxy.status()?
        };
        let monitoring_adapter = if operation == CoreOperation::AppExit {
            None
        } else {
            manager.monitoring_adapter().ok()
        };
        (status, proxy_status, monitoring_adapter)
    };

    let monitoring = app.state::<MonitoringSupervisor>();
    match monitoring_adapter {
        Some(adapter) => monitoring.resume(app.clone(), adapter)?,
        None => monitoring.mark_unavailable(app),
    }

    app.emit(CORE_STATUS_CHANGED, &status)
        .and_then(|_| app.emit("proxy://catalog-changed", ()))
        .map_err(|_| AppError::StateUnavailable)?;
    emit_status(app, &proxy_status)?;

    Ok(status)
}

#[cfg(test)]
mod tests {
    use super::should_stop_core_on_app_exit;
    use crate::core::CoreOwner;

    #[test]
    fn app_exit_leaves_service_core_to_windows_service_shutdown() {
        assert!(should_stop_core_on_app_exit(CoreOwner::Local));
        assert!(!should_stop_core_on_app_exit(CoreOwner::Service));
    }
}
