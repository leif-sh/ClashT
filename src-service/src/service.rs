use std::sync::atomic::{AtomicBool, Ordering};

use clasht_tun_protocol::{
    NonceWindow, ServiceErrorCode, ServicePhase, ServiceStatus, TunResponse, NONCE_CAPACITY,
    NONCE_TTL, PROTOCOL_VERSION,
};
use thiserror::Error;

use crate::ipc::{TunRequestHandler, ValidatedTunRequest};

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
                wake_server_pipe();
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

    let (data_paths, registered_user_sid) =
        crate::provision::load_current_machine_identity().map_err(service_runtime_error)?;
    let ipc_secret = crate::secret::load(&data_paths.secret).map_err(service_runtime_error)?;
    let mut request_handler = ServiceRequestHandler::new(&data_paths);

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

    run_ipc_loop(
        &stop_requested,
        &registered_user_sid,
        ipc_secret.as_bytes(),
        &mut request_handler,
    )?;
    let _ = shutdown_rx.try_recv();
    lifecycle
        .transition(ServicePhase::Stopping)
        .expect("running service must enter stopping");
    status_handle.set_service_status(service_status(
        ServiceState::StopPending,
        ServiceControlAccept::empty(),
        1,
        Duration::from_secs(15),
    ))?;

    request_handler
        .stop()
        .map_err(|_| service_runtime_error("privileged core cleanup failed"))?;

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
fn service_runtime_error(error: impl std::fmt::Display) -> windows_service::Error {
    windows_service::Error::Winapi(std::io::Error::other(error.to_string()))
}

struct ServiceRequestHandler {
    phase: ServicePhase,
    #[cfg(windows)]
    runtime: Option<crate::runtime::PrivilegedCore>,
}

impl Default for ServiceRequestHandler {
    fn default() -> Self {
        Self {
            phase: ServicePhase::Stopped,
            #[cfg(windows)]
            runtime: None,
        }
    }
}

impl ServiceRequestHandler {
    #[cfg(windows)]
    fn new(paths: &crate::provision::ServiceDataPaths) -> Self {
        match crate::runtime::PrivilegedCore::new(paths) {
            Ok(runtime) => Self {
                phase: ServicePhase::Stopped,
                runtime: Some(runtime),
            },
            Err(_) => Self {
                phase: ServicePhase::RecoveryRequired,
                runtime: None,
            },
        }
    }

    fn status(&self) -> ServiceStatus {
        ServiceStatus {
            protocol_version: PROTOCOL_VERSION,
            service_version: env!("CARGO_PKG_VERSION").to_owned(),
            core_version: "1.19.27".to_owned(),
            phase: self.phase.clone(),
            active_lease: self.active_lease(),
            recovery_attempts: 0,
        }
    }

    fn active_lease(&self) -> Option<uuid::Uuid> {
        #[cfg(windows)]
        {
            self.runtime
                .as_ref()
                .and_then(crate::runtime::PrivilegedCore::active_lease)
        }
        #[cfg(not(windows))]
        {
            None
        }
    }

    #[cfg(windows)]
    fn start(
        &mut self,
        config: &crate::core::ValidatedConfig,
    ) -> Result<(), crate::runtime::PrivilegedCoreError> {
        self.phase = ServicePhase::Starting;
        let result = self
            .runtime
            .as_mut()
            .ok_or(crate::runtime::PrivilegedCoreError::Network)
            .and_then(|runtime| runtime.start(config).map(|_| ()));
        self.phase = match &result {
            Ok(()) => ServicePhase::Running,
            Err(crate::runtime::PrivilegedCoreError::Network) => ServicePhase::RecoveryRequired,
            Err(_) => ServicePhase::Stopped,
        };
        result
    }

    #[cfg(windows)]
    fn reload(
        &mut self,
        config: &crate::core::ValidatedConfig,
    ) -> Result<(), crate::runtime::PrivilegedCoreError> {
        self.phase = ServicePhase::Reloading;
        let result = self
            .runtime
            .as_mut()
            .ok_or(crate::runtime::PrivilegedCoreError::Network)
            .and_then(|runtime| runtime.reload(config).map(|_| ()));
        self.phase = if result.is_ok() {
            ServicePhase::Running
        } else {
            ServicePhase::RecoveryRequired
        };
        result
    }

    #[cfg(windows)]
    fn stop(&mut self) -> Result<(), crate::runtime::PrivilegedCoreError> {
        self.phase = ServicePhase::Stopping;
        let result = self
            .runtime
            .as_mut()
            .ok_or(crate::runtime::PrivilegedCoreError::Network)
            .and_then(crate::runtime::PrivilegedCore::stop);
        self.phase = if result.is_ok() {
            ServicePhase::Stopped
        } else {
            ServicePhase::RecoveryRequired
        };
        result
    }
}

impl TunRequestHandler for ServiceRequestHandler {
    fn handle(&mut self, request: ValidatedTunRequest) -> TunResponse {
        match request {
            ValidatedTunRequest::GetStatus => TunResponse::Status(self.status()),
            #[cfg(windows)]
            ValidatedTunRequest::StartTun(config) => match self.start(&config) {
                Ok(()) => TunResponse::Completed(self.status()),
                Err(_) => TunResponse::Rejected {
                    code: if self.phase == ServicePhase::RecoveryRequired {
                        ServiceErrorCode::RecoveryRequired
                    } else {
                        ServiceErrorCode::CoreStartFailed
                    },
                },
            },
            #[cfg(windows)]
            ValidatedTunRequest::ReloadTun(config) => match self.reload(&config) {
                Ok(()) => TunResponse::Completed(self.status()),
                Err(_) => TunResponse::Rejected {
                    code: ServiceErrorCode::RecoveryRequired,
                },
            },
            #[cfg(windows)]
            ValidatedTunRequest::StopTun { .. } | ValidatedTunRequest::PrepareServiceUpgrade => {
                match self.stop() {
                    Ok(()) => TunResponse::Completed(self.status()),
                    Err(_) => TunResponse::Rejected {
                        code: ServiceErrorCode::NetworkCleanupFailed,
                    },
                }
            }
            #[cfg(windows)]
            ValidatedTunRequest::RepairNetworkState if self.phase == ServicePhase::Stopped => {
                TunResponse::Completed(self.status())
            }
            #[cfg(not(windows))]
            ValidatedTunRequest::StopTun { .. }
            | ValidatedTunRequest::RepairNetworkState
            | ValidatedTunRequest::PrepareServiceUpgrade
                if self.phase == ServicePhase::Stopped =>
            {
                TunResponse::Completed(self.status())
            }
            #[cfg(not(windows))]
            ValidatedTunRequest::StartTun(_) | ValidatedTunRequest::ReloadTun(_) => {
                TunResponse::Rejected {
                    code: ServiceErrorCode::CoreStartFailed,
                }
            }
            #[cfg(windows)]
            ValidatedTunRequest::RepairNetworkState => TunResponse::Rejected {
                code: ServiceErrorCode::RecoveryRequired,
            },
            #[cfg(not(windows))]
            ValidatedTunRequest::StopTun { .. }
            | ValidatedTunRequest::RepairNetworkState
            | ValidatedTunRequest::PrepareServiceUpgrade => TunResponse::Rejected {
                code: ServiceErrorCode::RecoveryRequired,
            },
        }
    }
}

#[cfg(windows)]
fn run_ipc_loop(
    stop_requested: &AtomicBool,
    registered_user_sid: &str,
    secret: &[u8; 32],
    handler: &mut ServiceRequestHandler,
) -> windows_service::Result<()> {
    use std::{io::Write, os::windows::io::AsRawHandle, time::Instant};
    use windows_sys::Win32::{
        Foundation::{GetLastError, ERROR_PIPE_CONNECTED},
        System::Pipes::{ConnectNamedPipe, DisconnectNamedPipe},
    };

    let mut nonces = NonceWindow::new(NONCE_TTL, NONCE_CAPACITY);
    while !stop_requested.load(Ordering::Acquire) {
        let pipe = crate::security::create_server_pipe(registered_user_sid)
            .map_err(service_runtime_error)?;
        let raw = pipe.as_raw_handle();
        let connected = unsafe { ConnectNamedPipe(raw, std::ptr::null_mut()) };
        if connected == 0 && unsafe { GetLastError() } != ERROR_PIPE_CONNECTED {
            return Err(service_runtime_error("named pipe connection failed"));
        }
        if stop_requested.load(Ordering::Acquire) {
            unsafe { DisconnectNamedPipe(raw) };
            break;
        }

        let mut pipe = std::fs::File::from(pipe);
        if let Ok(request) = read_frame(&mut pipe) {
            if let Ok(response) = crate::ipc::dispatch_authenticated_frame(
                secret,
                &mut nonces,
                &request,
                Instant::now(),
                handler,
            ) {
                let _ = pipe.write_all(&response).and_then(|()| pipe.flush());
            }
        }
        unsafe { DisconnectNamedPipe(raw) };
    }
    Ok(())
}

#[cfg(windows)]
fn read_frame(reader: &mut impl std::io::Read) -> Result<Vec<u8>, std::io::Error> {
    use clasht_tun_protocol::MAX_FRAME_BYTES;

    let mut prefix = [0_u8; 4];
    reader.read_exact(&mut prefix)?;
    let length = u32::from_le_bytes(prefix) as usize;
    if length > MAX_FRAME_BYTES {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "named pipe frame exceeds the protocol limit",
        ));
    }
    let mut frame = vec![0_u8; 4 + length];
    frame[..4].copy_from_slice(&prefix);
    reader.read_exact(&mut frame[4..])?;
    Ok(frame)
}

#[cfg(windows)]
fn wake_server_pipe() {
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_GENERIC_READ, FILE_GENERIC_WRITE, OPEN_EXISTING,
    };

    let name: Vec<u16> = clasht_tun_protocol::PIPE_NAME
        .encode_utf16()
        .chain(Some(0))
        .collect();
    let handle = unsafe {
        CreateFileW(
            name.as_ptr(),
            FILE_GENERIC_READ | FILE_GENERIC_WRITE,
            0,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            std::ptr::null_mut(),
        )
    };
    if handle != windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
        unsafe { windows_sys::Win32::Foundation::CloseHandle(handle) };
    }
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
    use super::{
        LifecycleError, ServiceLifecycle, ServiceRequestHandler, TunRequestHandler,
        ValidatedTunRequest,
    };
    use clasht_tun_protocol::{ServiceErrorCode, ServicePhase, TunResponse};
    use sha2::Digest;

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

    #[test]
    fn service_handler_reports_real_idle_status_without_claiming_tun_started() {
        let mut handler = ServiceRequestHandler::default();
        let response = handler.handle(ValidatedTunRequest::GetStatus);
        assert!(matches!(
            response,
            TunResponse::Status(status)
                if status.phase == ServicePhase::Stopped && status.active_lease.is_none()
        ));

        let config = crate::core::harden_tun_config(
            b"secret: controller\nrules: [MATCH,DIRECT]\n",
            sha2::Sha256::digest(b"secret: controller\nrules: [MATCH,DIRECT]\n").into(),
        )
        .unwrap();
        assert_eq!(
            handler.handle(ValidatedTunRequest::StartTun(config)),
            TunResponse::Rejected {
                code: ServiceErrorCode::RecoveryRequired,
            }
        );
    }
}
