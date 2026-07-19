use std::sync::atomic::{AtomicBool, Ordering};

use clasht_tun_protocol::ServicePhase;
use thiserror::Error;

#[derive(Debug, Eq, Error, PartialEq)]
pub enum LifecycleError {
    #[error("service lifecycle transition is not allowed")]
    InvalidTransition,
}

#[derive(Debug)]
pub struct ServiceLifecycle {
    phase: ServicePhase,
    stop_requested: AtomicBool,
}

impl Default for ServiceLifecycle {
    fn default() -> Self {
        Self {
            phase: ServicePhase::Stopped,
            stop_requested: AtomicBool::new(false),
        }
    }
}

impl ServiceLifecycle {
    pub fn transition(&mut self, next: ServicePhase) -> Result<(), LifecycleError> {
        // 合法边只允许状态机向运行、停止或显式恢复方向推进，禁止跳过 Starting/Stopping 伪造服务状态。
        let allowed = matches!(
            (&self.phase, &next),
            (ServicePhase::Stopped, ServicePhase::Starting)
                | (ServicePhase::Stopped, ServicePhase::Recovering)
                | (ServicePhase::Stopped, ServicePhase::VersionMismatch)
                | (ServicePhase::Starting, ServicePhase::Running)
                | (ServicePhase::Starting, ServicePhase::Stopping)
                | (ServicePhase::Starting, ServicePhase::RecoveryRequired)
                | (ServicePhase::Running, ServicePhase::Reloading)
                | (ServicePhase::Running, ServicePhase::Stopping)
                | (ServicePhase::Running, ServicePhase::Recovering)
                | (ServicePhase::Reloading, ServicePhase::Running)
                | (ServicePhase::Reloading, ServicePhase::Stopping)
                | (ServicePhase::Reloading, ServicePhase::RecoveryRequired)
                | (ServicePhase::Stopping, ServicePhase::Stopped)
                | (ServicePhase::Stopping, ServicePhase::RecoveryRequired)
                | (ServicePhase::Recovering, ServicePhase::Stopped)
                | (ServicePhase::Recovering, ServicePhase::Starting)
                | (ServicePhase::Recovering, ServicePhase::RecoveryRequired)
                | (ServicePhase::RecoveryRequired, ServicePhase::Recovering)
                | (ServicePhase::VersionMismatch, ServicePhase::Stopped)
        );
        if !allowed {
            return Err(LifecycleError::InvalidTransition);
        }
        self.phase = next;
        Ok(())
    }

    pub fn phase(&self) -> &ServicePhase {
        &self.phase
    }

    pub fn request_stop(&self) -> bool {
        !self.stop_requested.swap(true, Ordering::AcqRel)
    }

    pub fn stop_requested(&self) -> bool {
        self.stop_requested.load(Ordering::Acquire)
    }
}

#[cfg(windows)]
pub fn run_dispatcher() -> windows_service::Result<()> {
    windows_service::service_dispatcher::start(SERVICE_NAME, ffi_service_main)
}

#[cfg(windows)]
const SERVICE_NAME: &str = "clashTService";

#[cfg(windows)]
windows_service::define_windows_service!(ffi_service_main, service_main);

#[cfg(windows)]
fn service_main(_arguments: Vec<std::ffi::OsString>) {
    let _ = run_service();
}

#[cfg(windows)]
fn run_service() -> windows_service::Result<()> {
    use std::{
        sync::{mpsc, Arc},
        time::Duration,
    };
    use windows_service::{
        service::{ServiceControl, ServiceControlAccept, ServiceState},
        service_control_handler::{self, ServiceControlHandlerResult},
    };

    // SCM 回调只发送幂等停止信号，实际清理始终在服务主线程串行执行，避免控制回调与网络恢复互相抢锁。
    let stop_requested = Arc::new(AtomicBool::new(false));
    let handler_stop = Arc::clone(&stop_requested);
    let (shutdown_tx, shutdown_rx) = mpsc::channel();
    let event_handler = move |event| match event {
        ServiceControl::Interrogate | ServiceControl::PowerEvent(_) => {
            ServiceControlHandlerResult::NoError
        }
        ServiceControl::Stop | ServiceControl::Preshutdown | ServiceControl::Shutdown => {
            if !handler_stop.swap(true, Ordering::AcqRel) {
                let _ = shutdown_tx.send(());
            }
            ServiceControlHandlerResult::NoError
        }
        _ => ServiceControlHandlerResult::NotImplemented,
    };
    let status_handle = service_control_handler::register(SERVICE_NAME, event_handler)?;
    let mut lifecycle = ServiceLifecycle::default();
    lifecycle
        .transition(ServicePhase::Starting)
        .expect("stopped service must enter starting");
    status_handle.set_service_status(service_status(
        ServiceState::StartPending,
        ServiceControlAccept::empty(),
        1,
        Duration::from_secs(10),
    ))?;

    lifecycle
        .transition(ServicePhase::Running)
        .expect("starting service must enter running");
    status_handle.set_service_status(service_status(
        ServiceState::Running,
        ServiceControlAccept::STOP
            | ServiceControlAccept::PRESHUTDOWN
            | ServiceControlAccept::POWER_EVENT,
        0,
        Duration::ZERO,
    ))?;

    let _ = shutdown_rx.recv();
    lifecycle
        .transition(ServicePhase::Stopping)
        .expect("running service must enter stopping");
    status_handle.set_service_status(service_status(
        ServiceState::StopPending,
        ServiceControlAccept::empty(),
        1,
        Duration::from_secs(15),
    ))?;

    lifecycle
        .transition(ServicePhase::Stopped)
        .expect("stopping service must enter stopped");
    status_handle.set_service_status(service_status(
        ServiceState::Stopped,
        ServiceControlAccept::empty(),
        0,
        Duration::ZERO,
    ))?;
    Ok(())
}

#[cfg(windows)]
fn service_status(
    state: windows_service::service::ServiceState,
    accepted: windows_service::service::ServiceControlAccept,
    checkpoint: u32,
    wait_hint: std::time::Duration,
) -> windows_service::service::ServiceStatus {
    windows_service::service::ServiceStatus {
        service_type: windows_service::service::ServiceType::OWN_PROCESS,
        current_state: state,
        controls_accepted: accepted,
        exit_code: windows_service::service::ServiceExitCode::Win32(0),
        checkpoint,
        wait_hint,
        process_id: None,
    }
}

#[cfg(test)]
mod tests {
    use super::{LifecycleError, ServiceLifecycle};
    use clasht_tun_protocol::ServicePhase;

    #[test]
    fn service_lifecycle_accepts_only_forward_or_recovery_transitions() {
        let mut lifecycle = ServiceLifecycle::default();
        lifecycle.transition(ServicePhase::Starting).unwrap();
        lifecycle.transition(ServicePhase::Running).unwrap();
        assert_eq!(lifecycle.phase(), &ServicePhase::Running);
        lifecycle.transition(ServicePhase::Stopping).unwrap();
        lifecycle.transition(ServicePhase::Stopped).unwrap();

        assert_eq!(
            lifecycle.transition(ServicePhase::Running),
            Err(LifecycleError::InvalidTransition)
        );
        lifecycle.transition(ServicePhase::Recovering).unwrap();
        lifecycle
            .transition(ServicePhase::RecoveryRequired)
            .unwrap();
    }

    #[test]
    fn requesting_stop_is_idempotent() {
        let lifecycle = ServiceLifecycle::default();
        assert!(lifecycle.request_stop());
        assert!(!lifecycle.request_stop());
        assert!(lifecycle.stop_requested());
    }
}
