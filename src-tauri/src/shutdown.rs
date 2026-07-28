use std::{
    sync::atomic::{AtomicU8, Ordering},
    time::Duration,
};

use tauri::{AppHandle, ExitRequestApi, Manager};

use crate::{
    app_update::UpdateInstallGuard,
    commands::core::{run_from_app, CoreOperation},
    logging::StructuredLogService,
    tun::stop_background_service,
};

const EXIT_ACTIVE: u8 = 0;
const EXIT_CLEANING: u8 = 1;
const EXIT_READY: u8 = 2;
const EXIT_CORE_CLEANUP_TIMEOUT: Duration = Duration::from_secs(25);

#[derive(Default)]
pub(crate) struct AppExitCoordinator {
    phase: AtomicU8,
}

impl AppExitCoordinator {
    fn begin_cleanup(&self) -> bool {
        self.phase
            .compare_exchange(
                EXIT_ACTIVE,
                EXIT_CLEANING,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_ok()
    }

    fn mark_ready(&self) {
        self.phase.store(EXIT_READY, Ordering::Release);
    }

    fn is_ready(&self) -> bool {
        self.phase.load(Ordering::Acquire) == EXIT_READY
    }
}

pub(crate) fn request_app_exit(app: &AppHandle) {
    let coordinator = app.state::<AppExitCoordinator>();
    if !coordinator.begin_cleanup() {
        return;
    }

    hide_app(app);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let outcome = perform_exit_cleanup_async(&app).await;
        app.state::<StructuredLogService>().write(
            if outcome == "completed" {
                "info"
            } else {
                "error"
            },
            "application_exit_cleanup",
            outcome,
            None,
            None,
        );
        app.state::<AppExitCoordinator>().mark_ready();
        app.exit(0);
    });
}

async fn perform_exit_cleanup_async(app: &AppHandle) -> &'static str {
    let cleanup_app = app.clone();
    let core_cleanup =
        tauri::async_runtime::spawn_blocking(move || perform_core_exit_cleanup(&cleanup_app));
    let core_stopped = match tokio::time::timeout(EXIT_CORE_CLEANUP_TIMEOUT, core_cleanup).await {
        Ok(Ok(stopped)) => stopped,
        Ok(Err(_)) | Err(_) => false,
    };
    log_core_exit_cleanup(app, core_stopped);

    // Keep service shutdown in its own blocking task. The app must not exit until
    // this task completes, otherwise the OS can terminate it before the stop
    // control request reaches clashTService.
    let service_stopped = matches!(
        tauri::async_runtime::spawn_blocking(stop_background_service).await,
        Ok(Ok(()))
    );
    log_service_exit_cleanup(app, service_stopped);

    if core_stopped && service_stopped {
        "completed"
    } else {
        "failed"
    }
}

pub(crate) fn handle_exit_requested(app: &AppHandle, code: Option<i32>, api: &ExitRequestApi) {
    let coordinator = app.state::<AppExitCoordinator>();
    if coordinator.is_ready() {
        return;
    }

    if code == Some(tauri::RESTART_EXIT_CODE) {
        if coordinator.begin_cleanup() {
            hide_app(app);
            perform_exit_cleanup(app);
            coordinator.mark_ready();
        }
        return;
    }

    api.prevent_exit();
    request_app_exit(app);
}

fn hide_app(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.hide();
    }
    if let Some(tray) = app.tray_by_id("main") {
        let _ = tray.set_visible(false);
    }
}

fn perform_exit_cleanup(app: &AppHandle) {
    let core_stopped = perform_core_exit_cleanup(app);
    log_core_exit_cleanup(app, core_stopped);

    let service_stopped = stop_background_service().is_ok();
    log_service_exit_cleanup(app, service_stopped);
}

fn perform_core_exit_cleanup(app: &AppHandle) -> bool {
    app.state::<UpdateInstallGuard>().is_prepared()
        || run_from_app(app, CoreOperation::AppExit).is_ok()
}

fn log_core_exit_cleanup(app: &AppHandle, stopped: bool) {
    if !stopped {
        app.state::<StructuredLogService>().write(
            "error",
            "application_exit_core_stop",
            "failed",
            None,
            None,
        );
    }
}

fn log_service_exit_cleanup(app: &AppHandle, stopped: bool) {
    app.state::<StructuredLogService>().write(
        if stopped { "info" } else { "error" },
        "application_exit_service_stop",
        if stopped { "stopped" } else { "failed" },
        None,
        None,
    );
}

#[cfg(test)]
mod tests {
    use super::AppExitCoordinator;

    #[test]
    fn cleanup_can_only_start_once_and_ready_allows_final_exit() {
        let coordinator = AppExitCoordinator::default();

        assert!(coordinator.begin_cleanup());
        assert!(!coordinator.begin_cleanup());
        assert!(!coordinator.is_ready());

        coordinator.mark_ready();

        assert!(coordinator.is_ready());
        assert!(!coordinator.begin_cleanup());
    }
}
