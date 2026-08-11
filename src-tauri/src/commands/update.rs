use std::{sync::Mutex, time::Duration};

use tauri::{AppHandle, Emitter, Manager};

use crate::{
    app_update::{PreparedUpdateInstall, UpdateInstallGuard},
    commands::core::{run_from_app, CoreOperation},
    core::CoreManager,
    diagnostics::DiagnosticExportRegistry,
    error::{AppError, CommandError},
    logging::StructuredLogService,
    monitoring::MonitoringSupervisor,
    profile::{PauseReason, ProfileScheduler},
    proxy::{cancel_speed_tests_from_app, DelayJobRegistry},
    runtime::{NetworkSettingsRepository, RuntimeCoordinator},
    system_proxy::{emit_status, SystemProxyService},
    tun::{TunOrchestrator, TunTransitionPhase},
};

const DIAGNOSTIC_CLEANUP_TIMEOUT: Duration = Duration::from_secs(5);

#[tauri::command]
pub async fn prepare_update_install(
    app: AppHandle,
    version: String,
) -> Result<PreparedUpdateInstall, CommandError> {
    tauri::async_runtime::spawn_blocking(move || prepare_from_app(&app, version))
        .await
        .map_err(|_| CommandError::from(AppError::StateUnavailable))?
        .map_err(Into::into)
}

// 安装准备必须按固定顺序恢复代理并停止核心；任一步失败都解除门禁且不调用 updater。
fn prepare_from_app(app: &AppHandle, version: String) -> Result<PreparedUpdateInstall, AppError> {
    let guard = app.state::<UpdateInstallGuard>();
    guard.begin_prepare(&version)?;
    let scheduler = app.state::<ProfileScheduler>();
    scheduler.pause(PauseReason::Update);
    let mut stopped_snapshot: Option<PreparedUpdateInstall> = None;

    let result = (|| {
        let coordinator = app.state::<Mutex<RuntimeCoordinator>>();
        let _coordinator = coordinator.lock().map_err(|_| AppError::StateUnavailable)?;
        guard.confirm_preparing(&version)?;

        app.state::<Mutex<DelayJobRegistry>>()
            .lock()
            .map_err(|_| AppError::StateUnavailable)?
            .cancel_all();
        cancel_speed_tests_from_app(app)?;
        app.state::<DiagnosticExportRegistry>()
            .cancel_all_and_wait(DIAGNOSTIC_CLEANUP_TIMEOUT)?;

        let bypass = app
            .state::<Mutex<NetworkSettingsRepository>>()
            .lock()
            .map_err(|_| AppError::StateUnavailable)?
            .get()
            .bypass;
        let tun_status = app
            .state::<Mutex<TunOrchestrator>>()
            .lock()
            .map_err(|_| AppError::StateUnavailable)?
            .status();
        let core = app.state::<Mutex<CoreManager>>();
        let system_proxy = app.state::<Mutex<SystemProxyService>>();
        let mut core = core.lock().map_err(|_| AppError::StateUnavailable)?;
        let mut system_proxy = system_proxy
            .lock()
            .map_err(|_| AppError::StateUnavailable)?;
        let core_was_running = core.is_running();
        let core_owner = core.owner();
        let proxy_intended = system_proxy.intended_enabled();
        if tun_status.recovery_required
            || (tun_status.phase == TunTransitionPhase::Enabled
                && core_owner != crate::core::CoreOwner::Service)
        {
            return Err(AppError::TunRecoveryRequired);
        }

        let proxy_status = system_proxy
            .restore_for_lifecycle(true)
            .map_err(|_| AppError::UpdateProxyRestoreFailed)?;
        if core_was_running && core.stop().is_err() {
            if should_restore_proxy_after_stop_failure(core_owner)
                && system_proxy.reenable_if_intended(&bypass).is_err()
            {
                return Err(AppError::UpdateRecoveryFailed);
            }
            return Err(if core_owner == crate::core::CoreOwner::Service {
                AppError::TunRecoveryRequired
            } else {
                AppError::UpdateCoreStopFailed
            });
        }
        let core_status = core.status();
        let prepared = PreparedUpdateInstall {
            version,
            core_owner,
            core_was_running,
            proxy_intended,
            tun_was_active: tun_status.phase == TunTransitionPhase::Enabled,
            tun_recovery_required: tun_status.recovery_required,
        };
        // 从这里开始的任何失败都发生在停机之后，必须持有快照以恢复原运行态。
        stopped_snapshot = Some(prepared.clone());
        drop(system_proxy);
        drop(core);

        app.state::<MonitoringSupervisor>().mark_unavailable(app);
        app.emit("core://status-changed", &core_status)
            .map_err(|_| AppError::StateUnavailable)?;
        emit_status(app, &proxy_status)?;

        guard.mark_prepared(prepared.clone())?;
        app.state::<StructuredLogService>().write(
            "info",
            "update_install_prepared",
            "ready",
            None,
            None,
        );
        Ok(prepared)
    })();

    if let Err(error) = result {
        let recovery = match stopped_snapshot {
            Some(prepared) if prepared.core_was_running => {
                run_from_app(app, CoreOperation::Start).map(|_| ())
            }
            _ => Ok(()),
        };
        scheduler.resume(PauseReason::Update);
        guard.cancel_prepare();
        if recovery.is_err() {
            app.state::<StructuredLogService>().write(
                "error",
                "update_prepare_recovery",
                "failed",
                None,
                None,
            );
            return Err(AppError::UpdateRecoveryFailed);
        }
        return Err(error);
    }
    result
}

fn should_restore_proxy_after_stop_failure(owner: crate::core::CoreOwner) -> bool {
    owner == crate::core::CoreOwner::Local
}

#[tauri::command]
pub async fn abort_update_install(app: AppHandle) -> Result<(), CommandError> {
    tauri::async_runtime::spawn_blocking(move || abort_from_app(&app))
        .await
        .map_err(|_| CommandError::from(AppError::StateUnavailable))?
        .map_err(Into::into)
}

fn abort_from_app(app: &AppHandle) -> Result<(), AppError> {
    let guard = app.state::<UpdateInstallGuard>();
    let Some(prepared) = guard.begin_recovery()? else {
        return Ok(());
    };

    let recovery = if prepared.core_was_running {
        run_from_app(app, CoreOperation::Start).map(|_| ())
    } else {
        Ok(())
    };
    app.state::<ProfileScheduler>().resume(PauseReason::Update);
    guard.finish_recovery();
    app.state::<StructuredLogService>().write(
        if recovery.is_ok() { "info" } else { "error" },
        "update_install_aborted",
        if recovery.is_ok() {
            "restored"
        } else {
            "failed"
        },
        None,
        None,
    );
    recovery
}

#[cfg(test)]
mod tests {
    use crate::core::CoreOwner;

    use super::should_restore_proxy_after_stop_failure;

    #[test]
    fn failed_service_stop_never_reenables_the_local_proxy_path() {
        assert!(should_restore_proxy_after_stop_failure(CoreOwner::Local));
        assert!(!should_restore_proxy_after_stop_failure(CoreOwner::Service));
    }
}
