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
const EXIT_CLEANUP_TIMEOUT: Duration = Duration::from_secs(25);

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
        let cleanup_app = app.clone();
        let cleanup =
            tauri::async_runtime::spawn_blocking(move || perform_exit_cleanup(&cleanup_app));
        let outcome = match tokio::time::timeout(EXIT_CLEANUP_TIMEOUT, cleanup).await {
            Ok(Ok(())) => "completed",
            Ok(Err(_)) => "failed",
            Err(_) => "timed_out",
        };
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
    if !app.state::<UpdateInstallGuard>().is_prepared() {
        let core_stop = run_from_app(app, CoreOperation::AppExit);
        if core_stop.is_err() {
            app.state::<StructuredLogService>().write(
                "error",
                "application_exit_core_stop",
                "failed",
                None,
                None,
            );
        }
    }

    let service_stop = stop_background_service();
    app.state::<StructuredLogService>().write(
        if service_stop.is_ok() {
            "info"
        } else {
            "error"
        },
        "application_exit_service_stop",
        if service_stop.is_ok() {
            "stopped"
        } else {
            "failed"
        },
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
