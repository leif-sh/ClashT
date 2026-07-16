use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

use tauri::{AppHandle, Emitter, Manager};

use crate::{
    error::AppError,
    runtime::RuntimeCoordinator,
    system_proxy::{SystemProxyService, SystemProxyState, SystemProxyStatus},
};

pub(crate) const STATUS_CHANGED: &str = "system-proxy://status-changed";
const MANAGED_INTERVAL: Duration = Duration::from_secs(3);
const IDLE_INTERVAL: Duration = Duration::from_secs(30);

pub(crate) struct SystemProxyReconciler {
    cancelled: Arc<AtomicBool>,
    cancel_notify: Arc<tokio::sync::Notify>,
    last_status: Mutex<SystemProxyStatus>,
}

impl SystemProxyReconciler {
    pub(crate) fn start(app: AppHandle, initial: &SystemProxyStatus) -> Self {
        let cancelled = Arc::new(AtomicBool::new(false));
        let task_cancelled = cancelled.clone();
        let cancel_notify = Arc::new(tokio::sync::Notify::new());
        let task_notify = cancel_notify.clone();
        let mut managed = initial.state == SystemProxyState::Managed;
        tauri::async_runtime::spawn(async move {
            loop {
                if tokio::time::timeout(poll_interval(managed), task_notify.notified())
                    .await
                    .is_ok()
                {
                    break;
                }
                if task_cancelled.load(Ordering::Acquire) {
                    break;
                }
                if let Ok(status) = reconcile_from_app(&app) {
                    managed = status.state == SystemProxyState::Managed;
                }
            }
        });
        Self {
            cancelled,
            cancel_notify,
            last_status: Mutex::new(initial.clone()),
        }
    }

    fn record(&self, status: &SystemProxyStatus) -> bool {
        let Ok(mut last_status) = self.last_status.lock() else {
            return true;
        };
        if *last_status == *status {
            false
        } else {
            *last_status = status.clone();
            true
        }
    }
}

fn poll_interval(managed: bool) -> Duration {
    if managed {
        MANAGED_INTERVAL
    } else {
        IDLE_INTERVAL
    }
}

impl Drop for SystemProxyReconciler {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
        self.cancel_notify.notify_waiters();
    }
}

pub(crate) fn reconcile_from_app(app: &AppHandle) -> Result<SystemProxyStatus, AppError> {
    let coordinator = app.state::<Mutex<RuntimeCoordinator>>();
    let service = app.state::<Mutex<SystemProxyService>>();
    let status = {
        let _coordinator = coordinator.lock().map_err(|_| AppError::StateUnavailable)?;
        service
            .lock()
            .map_err(|_| AppError::StateUnavailable)?
            .reconcile()?
    };
    emit_status(app, &status)?;
    Ok(status)
}

pub(crate) fn emit_status(app: &AppHandle, status: &SystemProxyStatus) -> Result<(), AppError> {
    if app
        .try_state::<SystemProxyReconciler>()
        .is_some_and(|reconciler| !reconciler.record(status))
    {
        return Ok(());
    }
    app.emit(STATUS_CHANGED, status)
        .map_err(|_| AppError::StateUnavailable)
}

#[cfg(test)]
mod tests {
    use std::{
        sync::{atomic::AtomicBool, Arc, Mutex},
        time::Duration,
    };

    use crate::system_proxy::{SystemProxyState, SystemProxyStatus};

    use super::{poll_interval, SystemProxyReconciler};

    #[test]
    fn managed_proxy_uses_bounded_high_frequency_reconciliation() {
        assert_eq!(poll_interval(true), Duration::from_secs(3));
        assert_eq!(poll_interval(false), Duration::from_secs(30));
    }

    #[test]
    fn unchanged_status_is_not_published_repeatedly() {
        let initial = SystemProxyStatus {
            state: SystemProxyState::Disabled,
            enabled: false,
        };
        let reconciler = SystemProxyReconciler {
            cancelled: Arc::new(AtomicBool::new(false)),
            cancel_notify: Arc::new(tokio::sync::Notify::new()),
            last_status: Mutex::new(initial.clone()),
        };

        assert!(!reconciler.record(&initial));
        assert!(reconciler.record(&SystemProxyStatus {
            state: SystemProxyState::Managed,
            enabled: true,
        }));
        assert!(!reconciler.record(&SystemProxyStatus {
            state: SystemProxyState::Managed,
            enabled: true,
        }));
    }
}
