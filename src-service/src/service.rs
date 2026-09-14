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
#[derive(Default)]
struct ActiveServerPipe {
    state: std::sync::Mutex<Option<ActiveServerPipeHandle>>,
}

#[cfg(windows)]
struct ActiveServerPipeHandle {
    duplicate: std::fs::File,
}

#[cfg(windows)]
impl ActiveServerPipe {
    fn register<'a>(
        &'a self,
        pipe: &std::fs::File,
    ) -> Result<ActiveServerPipeRegistration<'a>, std::io::Error> {
        let duplicate = pipe.try_clone()?;
        let mut state = self
            .state
            .lock()
            .map_err(|_| std::io::Error::other("active server pipe is unavailable"))?;
        *state = Some(ActiveServerPipeHandle { duplicate });
        Ok(ActiveServerPipeRegistration { pipe: self })
    }

    fn interrupt(&self) {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::{Pipes::DisconnectNamedPipe, IO::CancelIoEx};

        let duplicate = {
            let Ok(state) = self.state.lock() else {
                return;
            };
            state
                .as_ref()
                .and_then(|active| active.duplicate.try_clone().ok())
        };
        let Some(duplicate) = duplicate else {
            return;
        };
        let raw = duplicate.as_raw_handle();
        unsafe {
            CancelIoEx(raw, std::ptr::null_mut());
            DisconnectNamedPipe(raw);
        }
    }

    fn clear(&self) {
        if let Ok(mut state) = self.state.lock() {
            *state = None;
        }
    }
}

#[cfg(windows)]
struct ActiveServerPipeRegistration<'a> {
    pipe: &'a ActiveServerPipe,
}

#[cfg(windows)]
impl Drop for ActiveServerPipeRegistration<'_> {
    fn drop(&mut self) {
        self.pipe.clear();
    }
}

#[cfg(windows)]
fn run_service() -> windows_service::Result<()> {
    use std::{
        sync::{mpsc, Arc, Mutex},
        thread,
        time::Duration,
    };
    use windows_service::{
        service::{PowerEventParam, ServiceControl, ServiceControlAccept, ServiceState},
        service_control_handler::{self, ServiceControlHandlerResult},
    };

    // SCM 回调只入队幂等事件；实际核心与网络操作在线程锁下串行执行，避免回调重入。
    let stop_requested = Arc::new(AtomicBool::new(false));
    let handler_stop = Arc::clone(&stop_requested);
    let active_pipe = Arc::new(ActiveServerPipe::default());
    let handler_active_pipe = Arc::clone(&active_pipe);
    let status_handle_slot = Arc::new(Mutex::new(
        None::<service_control_handler::ServiceStatusHandle>,
    ));
    let handler_status = Arc::clone(&status_handle_slot);
    let (runtime_event_tx, runtime_event_rx) = mpsc::channel();
    let handler_events = runtime_event_tx.clone();
    let event_handler = move |event| match event {
        ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
        ServiceControl::PowerEvent(
            PowerEventParam::ResumeAutomatic
            | PowerEventParam::ResumeSuspend
            | PowerEventParam::ResumeCritical,
        ) => {
            let _ = handler_events.send(ServiceRuntimeEvent::NetworkChanged);
            ServiceControlHandlerResult::NoError
        }
        ServiceControl::PowerEvent(_) => ServiceControlHandlerResult::NoError,
        ServiceControl::Stop | ServiceControl::Preshutdown | ServiceControl::Shutdown => {
            if !handler_stop.swap(true, Ordering::AcqRel) {
                if let Ok(status_handle) = handler_status.lock() {
                    if let Some(status_handle) = *status_handle {
                        let _ = status_handle.set_service_status(service_status(
                            ServiceState::StopPending,
                            ServiceControlAccept::empty(),
                            1,
                            Duration::from_secs(15),
                        ));
                    }
                }
                let _ = handler_events.send(ServiceRuntimeEvent::Shutdown);
                handler_active_pipe.interrupt();
                wake_server_pipe();
            }
            ServiceControlHandlerResult::NoError
        }
        _ => ServiceControlHandlerResult::NotImplemented,
    };
    let status_handle = service_control_handler::register(SERVICE_NAME, event_handler)?;
    *status_handle_slot
        .lock()
        .map_err(|_| service_runtime_error("service status handle is unavailable"))? =
        Some(status_handle);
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
    let request_handler = Arc::new(Mutex::new(ServiceRequestHandler::new(
        &data_paths,
        Arc::clone(&stop_requested),
    )));
    let interface_notification = IpInterfaceNotification::register(runtime_event_tx.clone())
        .map_err(service_runtime_error)?;
    let recovery_handler = Arc::clone(&request_handler);
    let recovery_stop = Arc::clone(&stop_requested);
    let recovery_thread = thread::spawn(move || {
        run_recovery_loop(runtime_event_rx, &recovery_handler, &recovery_stop);
    });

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

    let ipc_result = run_ipc_loop(
        &stop_requested,
        &registered_user_sid,
        ipc_secret.as_bytes(),
        &request_handler,
        &active_pipe,
    );
    drop(interface_notification);
    let _ = runtime_event_tx.send(ServiceRuntimeEvent::Shutdown);
    let recovery_result = recovery_thread
        .join()
        .map_err(|_| service_runtime_error("network recovery worker failed"));
    lifecycle
        .transition(ServicePhase::Stopping)
        .expect("running service must enter stopping");
    status_handle.set_service_status(service_status(
        ServiceState::StopPending,
        ServiceControlAccept::empty(),
        2,
        Duration::from_secs(15),
    ))?;

    let cleanup_result = request_handler
        .lock()
        .map_err(|_| service_runtime_error("service request state is unavailable"))
        .and_then(|mut handler| {
            handler
                .stop()
                .map_err(|_| service_runtime_error("privileged core cleanup failed"))
        });

    lifecycle
        .transition(ServicePhase::Stopped)
        .expect("stopping service must enter stopped");
    status_handle.set_service_status(service_status(
        ServiceState::Stopped,
        ServiceControlAccept::empty(),
        0,
        Duration::ZERO,
    ))?;
    recovery_result?;
    cleanup_result?;
    ipc_result
}

#[cfg(windows)]
fn service_runtime_error(error: impl std::fmt::Display) -> windows_service::Error {
    windows_service::Error::Winapi(std::io::Error::other(error.to_string()))
}

struct ServiceRequestHandler {
    phase: ServicePhase,
    routing_runtime: Option<std::path::PathBuf>,
    routing_assets_version: String,
    #[cfg(windows)]
    runtime: Option<crate::runtime::PrivilegedCore>,
    #[cfg(windows)]
    recovery: crate::network::NetworkRecoveryController,
}

impl Default for ServiceRequestHandler {
    fn default() -> Self {
        Self {
            phase: ServicePhase::Stopped,
            routing_runtime: None,
            routing_assets_version: crate::installer::ROUTING_ASSETS_VERSION.to_owned(),
            #[cfg(windows)]
            runtime: None,
            #[cfg(windows)]
            recovery: crate::network::NetworkRecoveryController::default(),
        }
    }
}

impl ServiceRequestHandler {
    #[cfg(windows)]
    fn new(
        paths: &crate::provision::ServiceDataPaths,
        stop_requested: std::sync::Arc<AtomicBool>,
    ) -> Self {
        match crate::runtime::PrivilegedCore::new(paths, stop_requested) {
            Ok(runtime) => Self {
                phase: ServicePhase::Stopped,
                routing_runtime: Some(paths.runtime.clone()),
                routing_assets_version: crate::routing::active_version(&paths.runtime),
                runtime: Some(runtime),
                recovery: crate::network::NetworkRecoveryController::default(),
            },
            Err(_) => Self {
                phase: ServicePhase::RecoveryRequired,
                routing_runtime: Some(paths.runtime.clone()),
                routing_assets_version: crate::routing::active_version(&paths.runtime),
                runtime: None,
                recovery: crate::network::NetworkRecoveryController::default(),
            },
        }
    }

    fn status(&self) -> ServiceStatus {
        ServiceStatus {
            protocol_version: PROTOCOL_VERSION,
            service_version: env!("CARGO_PKG_VERSION").to_owned(),
            core_version: "1.19.30".to_owned(),
            routing_assets_version: self.routing_assets_version.clone(),
            phase: self.phase.clone(),
            active_lease: self.active_lease(),
            recovery_attempts: self.recovery_attempts(),
        }
    }

    fn recovery_attempts(&self) -> u8 {
        #[cfg(windows)]
        {
            self.recovery.status().attempts
        }
        #[cfg(not(windows))]
        {
            0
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

    #[cfg(windows)]
    fn notify_network_change(&mut self, now: std::time::Instant) {
        if matches!(self.phase, ServicePhase::Running | ServicePhase::Recovering)
            && self.active_lease().is_some()
        {
            self.recovery.notify_network_change(now);
            self.phase = ServicePhase::Recovering;
        }
    }

    #[cfg(windows)]
    fn tick_recovery(&mut self, now: std::time::Instant) {
        let Some(runtime) = self.runtime.as_mut() else {
            self.phase = ServicePhase::RecoveryRequired;
            return;
        };
        let result = self.recovery.tick(now, runtime);
        self.phase = match result {
            Ok(status) => match status.phase {
                crate::network::NetworkRecoveryPhase::Idle => {
                    if self.active_lease().is_some() {
                        ServicePhase::Running
                    } else {
                        ServicePhase::Stopped
                    }
                }
                crate::network::NetworkRecoveryPhase::Debouncing
                | crate::network::NetworkRecoveryPhase::WaitingRetry => ServicePhase::Recovering,
                crate::network::NetworkRecoveryPhase::RecoveryRequired => {
                    ServicePhase::RecoveryRequired
                }
            },
            Err(_) => ServicePhase::RecoveryRequired,
        };
    }

    #[cfg(windows)]
    fn next_recovery_action_at(&self) -> Option<std::time::Instant> {
        self.recovery.next_action_at()
    }

    #[cfg(windows)]
    fn repair_network_state(&mut self) -> Result<(), crate::network::NetworkRecoveryError> {
        if self.phase == ServicePhase::Stopped {
            return Ok(());
        }
        if self.phase != ServicePhase::RecoveryRequired {
            return Err(crate::network::NetworkRecoveryError::Backend);
        }
        let runtime = self
            .runtime
            .as_mut()
            .ok_or(crate::network::NetworkRecoveryError::Backend)?;
        self.recovery.repair(runtime)?;
        self.phase = ServicePhase::Stopped;
        Ok(())
    }
}

impl TunRequestHandler for ServiceRequestHandler {
    fn handle(&mut self, request: ValidatedTunRequest) -> TunResponse {
        match request {
            ValidatedTunRequest::GetStatus => TunResponse::Status(self.status()),
            ValidatedTunRequest::InstallRoutingBundle {
                bundle,
                bundle_sha256,
                version,
                manifest_signature,
                allow_downgrade,
            } => {
                if self.phase != ServicePhase::Stopped || self.active_lease().is_some() {
                    return TunResponse::Rejected {
                        code: ServiceErrorCode::RecoveryRequired,
                    };
                }
                let Some(runtime) = self.routing_runtime.as_deref() else {
                    return TunResponse::Rejected {
                        code: ServiceErrorCode::RoutingAssetsInvalid,
                    };
                };
                match crate::routing::install_bundle(
                    runtime,
                    &bundle,
                    bundle_sha256,
                    &version,
                    &manifest_signature,
                    allow_downgrade,
                ) {
                    Ok(version) => {
                        self.routing_assets_version = version;
                        TunResponse::Completed(self.status())
                    }
                    Err(crate::routing::RoutingBundleError::Downgrade) => TunResponse::Rejected {
                        code: ServiceErrorCode::RoutingAssetsVersionMismatch,
                    },
                    Err(_) => TunResponse::Rejected {
                        code: ServiceErrorCode::RoutingAssetsInvalid,
                    },
                }
            }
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
            ValidatedTunRequest::RepairNetworkState => match self.repair_network_state() {
                Ok(()) => TunResponse::Completed(self.status()),
                Err(_) => TunResponse::Rejected {
                    code: ServiceErrorCode::RecoveryRequired,
                },
            },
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
    handler: &std::sync::Mutex<ServiceRequestHandler>,
    active_pipe: &ActiveServerPipe,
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
        let mut pipe = std::fs::File::from(pipe);
        let _registration = active_pipe.register(&pipe).map_err(service_runtime_error)?;
        if stop_requested.load(Ordering::Acquire) {
            break;
        }
        let raw = pipe.as_raw_handle();
        let connected = unsafe { ConnectNamedPipe(raw, std::ptr::null_mut()) };
        if connected == 0 && unsafe { GetLastError() } != ERROR_PIPE_CONNECTED {
            if stop_requested.load(Ordering::Acquire) {
                break;
            }
            return Err(service_runtime_error("named pipe connection failed"));
        }
        if stop_requested.load(Ordering::Acquire) {
            unsafe { DisconnectNamedPipe(raw) };
            break;
        }

        if let Ok(Some(request)) = read_frame(&mut pipe, stop_requested) {
            if stop_requested.load(Ordering::Acquire) {
                unsafe { DisconnectNamedPipe(raw) };
                break;
            }
            if let Ok(mut handler) = handler.lock() {
                if let Ok(response) = crate::ipc::dispatch_authenticated_frame(
                    secret,
                    &mut nonces,
                    &request,
                    Instant::now(),
                    &mut *handler,
                ) {
                    let _ = pipe
                        .write_all(&response)
                        .and_then(|()| flush_pipe_response(&pipe));
                }
            }
        }
        unsafe { DisconnectNamedPipe(raw) };
    }
    Ok(())
}

#[cfg(windows)]
#[derive(Clone, Copy)]
enum ServiceRuntimeEvent {
    NetworkChanged,
    Shutdown,
}

#[cfg(windows)]
fn run_recovery_loop(
    events: std::sync::mpsc::Receiver<ServiceRuntimeEvent>,
    handler: &std::sync::Mutex<ServiceRequestHandler>,
    stop_requested: &AtomicBool,
) {
    use std::{sync::mpsc::RecvTimeoutError, time::Instant};

    loop {
        let next_action = handler
            .lock()
            .ok()
            .and_then(|handler| handler.next_recovery_action_at());
        let event = if let Some(due) = next_action {
            match events.recv_timeout(due.saturating_duration_since(Instant::now())) {
                Ok(event) => Some(event),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => break,
            }
        } else {
            match events.recv() {
                Ok(event) => Some(event),
                Err(_) => break,
            }
        };
        if stop_requested.load(Ordering::Acquire) {
            break;
        }
        let Some(mut handler) = handler.lock().ok() else {
            break;
        };
        match event {
            Some(ServiceRuntimeEvent::NetworkChanged) => {
                handler.notify_network_change(Instant::now());
            }
            Some(ServiceRuntimeEvent::Shutdown) => break,
            None => handler.tick_recovery(Instant::now()),
        }
    }
}

#[cfg(windows)]
struct IpInterfaceNotification {
    handle: windows_sys::Win32::Foundation::HANDLE,
    _sender: Box<std::sync::mpsc::Sender<ServiceRuntimeEvent>>,
}

#[cfg(windows)]
impl IpInterfaceNotification {
    fn register(
        sender: std::sync::mpsc::Sender<ServiceRuntimeEvent>,
    ) -> Result<Self, std::io::Error> {
        use windows_sys::Win32::{
            Foundation::NO_ERROR, NetworkManagement::IpHelper::NotifyIpInterfaceChange,
            Networking::WinSock::AF_UNSPEC,
        };

        let sender = Box::new(sender);
        let mut handle = std::ptr::null_mut();
        // SAFETY: the boxed sender outlives the registration and Drop cancels callbacks first.
        let status = unsafe {
            NotifyIpInterfaceChange(
                AF_UNSPEC,
                Some(ip_interface_changed),
                (&*sender as *const std::sync::mpsc::Sender<ServiceRuntimeEvent>).cast(),
                false,
                &mut handle,
            )
        };
        if status != NO_ERROR {
            return Err(std::io::Error::from_raw_os_error(status as i32));
        }
        Ok(Self {
            handle,
            _sender: sender,
        })
    }
}

#[cfg(windows)]
impl Drop for IpInterfaceNotification {
    fn drop(&mut self) {
        // SAFETY: handle was returned by NotifyIpInterfaceChange and is cancelled once here.
        unsafe {
            windows_sys::Win32::NetworkManagement::IpHelper::CancelMibChangeNotify2(self.handle)
        };
    }
}

#[cfg(windows)]
unsafe extern "system" fn ip_interface_changed(
    context: *const std::ffi::c_void,
    _row: *const windows_sys::Win32::NetworkManagement::IpHelper::MIB_IPINTERFACE_ROW,
    _notification_type: windows_sys::Win32::NetworkManagement::IpHelper::MIB_NOTIFICATION_TYPE,
) {
    let Some(sender) = context
        .cast::<std::sync::mpsc::Sender<ServiceRuntimeEvent>>()
        .as_ref()
    else {
        return;
    };
    let _ = sender.send(ServiceRuntimeEvent::NetworkChanged);
}

#[cfg(windows)]
fn flush_pipe_response(pipe: &std::fs::File) -> Result<(), std::io::Error> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::FlushFileBuffers;

    if unsafe { FlushFileBuffers(pipe.as_raw_handle()) } == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(windows)]
fn read_frame(
    reader: &mut std::fs::File,
    stop_requested: &AtomicBool,
) -> Result<Option<Vec<u8>>, std::io::Error> {
    use std::{io::Read, os::windows::io::AsRawHandle, thread, time::Instant};

    use clasht_tun_protocol::{IPC_REQUEST_TIMEOUT, MAX_FRAME_BYTES};
    use windows_sys::Win32::System::Pipes::PeekNamedPipe;

    fn wait_for_bytes(
        reader: &std::fs::File,
        minimum: usize,
        stop_requested: &AtomicBool,
        deadline: Instant,
    ) -> Result<bool, std::io::Error> {
        loop {
            if stop_requested.load(Ordering::Acquire) {
                return Ok(false);
            }
            let mut available = 0_u32;
            if unsafe {
                PeekNamedPipe(
                    reader.as_raw_handle(),
                    std::ptr::null_mut(),
                    0,
                    std::ptr::null_mut(),
                    &mut available,
                    std::ptr::null_mut(),
                )
            } == 0
            {
                return Err(std::io::Error::last_os_error());
            }
            if available as usize >= minimum {
                return Ok(true);
            }
            if Instant::now() >= deadline {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "named pipe request timed out",
                ));
            }
            thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    let deadline = Instant::now() + IPC_REQUEST_TIMEOUT;
    if !wait_for_bytes(reader, 4, stop_requested, deadline)? {
        return Ok(None);
    }
    let mut prefix = [0_u8; 4];
    reader.read_exact(&mut prefix)?;
    let length = u32::from_le_bytes(prefix) as usize;
    if length > MAX_FRAME_BYTES {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "named pipe frame exceeds the protocol limit",
        ));
    }
    if !wait_for_bytes(reader, length, stop_requested, deadline)? {
        return Ok(None);
    }
    let mut frame = vec![0_u8; 4 + length];
    frame[..4].copy_from_slice(&prefix);
    reader.read_exact(&mut frame[4..])?;
    Ok(Some(frame))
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

    #[cfg(windows)]
    #[test]
    fn repair_request_never_relabels_a_running_core_as_stopped() {
        let mut handler = ServiceRequestHandler {
            phase: ServicePhase::Running,
            ..ServiceRequestHandler::default()
        };

        assert_eq!(
            handler.handle(ValidatedTunRequest::RepairNetworkState),
            TunResponse::Rejected {
                code: ServiceErrorCode::RecoveryRequired,
            }
        );
        assert_eq!(handler.phase, ServicePhase::Running);
    }

    #[cfg(windows)]
    #[test]
    fn ip_interface_notification_registration_is_cancellable() {
        let (sender, _events) = std::sync::mpsc::channel();
        let notification = super::IpInterfaceNotification::register(sender).unwrap();
        drop(notification);
    }

    #[cfg(windows)]
    #[test]
    fn pending_pipe_read_stops_without_waiting_for_a_client_frame() {
        use std::sync::atomic::AtomicBool;

        let pipe = crate::security::create_server_pipe("S-1-5-21-100-200-300-1001").unwrap();
        let mut pipe = std::fs::File::from(pipe);
        let stop_requested = AtomicBool::new(true);

        assert!(super::read_frame(&mut pipe, &stop_requested)
            .unwrap()
            .is_none());
    }

    #[cfg(windows)]
    #[test]
    fn response_body_is_drained_before_the_server_disconnects() {
        use std::{
            fs::File,
            io::{Read, Write},
            os::windows::io::{AsRawHandle, FromRawHandle, RawHandle},
            thread,
            time::Duration,
        };
        use windows_sys::Win32::{
            Foundation::{GetLastError, ERROR_PIPE_CONNECTED, INVALID_HANDLE_VALUE},
            Storage::FileSystem::{
                CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_GENERIC_READ, FILE_GENERIC_WRITE,
                OPEN_EXISTING, PIPE_ACCESS_DUPLEX,
            },
            System::Pipes::{
                ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
                PIPE_TYPE_MESSAGE, PIPE_WAIT,
            },
        };

        let pipe_name = format!(
            r"\\.\pipe\clashT.flush-test.{}.{}",
            std::process::id(),
            uuid::Uuid::new_v4()
        );
        let pipe_name: Vec<u16> = pipe_name.encode_utf16().chain(Some(0)).collect();
        let server_handle = unsafe {
            CreateNamedPipeW(
                pipe_name.as_ptr(),
                PIPE_ACCESS_DUPLEX,
                PIPE_TYPE_MESSAGE | PIPE_READMODE_BYTE | PIPE_WAIT,
                1,
                4096,
                4096,
                0,
                std::ptr::null(),
            )
        };
        assert_ne!(server_handle, INVALID_HANDLE_VALUE);
        let mut server = unsafe { File::from_raw_handle(server_handle as RawHandle) };
        let server_thread = thread::spawn(move || {
            let server_handle = server.as_raw_handle();
            let connected = unsafe { ConnectNamedPipe(server_handle, std::ptr::null_mut()) };
            assert!(connected != 0 || unsafe { GetLastError() } == ERROR_PIPE_CONNECTED);
            let response = clasht_tun_protocol::encode_frame(b"ready").unwrap();
            server.write_all(&response).unwrap();
            super::flush_pipe_response(&server).unwrap();
            unsafe { DisconnectNamedPipe(server_handle) };
        });

        let client_handle = unsafe {
            CreateFileW(
                pipe_name.as_ptr(),
                FILE_GENERIC_READ | FILE_GENERIC_WRITE,
                0,
                std::ptr::null(),
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                std::ptr::null_mut(),
            )
        };
        assert_ne!(client_handle, INVALID_HANDLE_VALUE);
        let mut client = unsafe { File::from_raw_handle(client_handle as RawHandle) };
        let mut prefix = [0_u8; 4];
        client.read_exact(&mut prefix).unwrap();
        thread::sleep(Duration::from_millis(50));
        let mut body = vec![0_u8; u32::from_le_bytes(prefix) as usize];
        client.read_exact(&mut body).unwrap();

        server_thread.join().unwrap();
        assert_eq!(body, b"ready");
    }

    #[cfg(windows)]
    #[test]
    fn active_pipe_interrupts_a_blocked_response_flush() {
        use std::{
            fs::File,
            io::Write,
            os::windows::io::{AsRawHandle, FromRawHandle, RawHandle},
            sync::{mpsc, Arc},
            thread,
            time::Duration,
        };
        use windows_sys::Win32::{
            Foundation::{GetLastError, ERROR_PIPE_CONNECTED, INVALID_HANDLE_VALUE},
            Storage::FileSystem::{
                CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_GENERIC_READ, FILE_GENERIC_WRITE,
                OPEN_EXISTING, PIPE_ACCESS_DUPLEX,
            },
            System::Pipes::{
                ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_TYPE_MESSAGE,
                PIPE_WAIT,
            },
        };

        let pipe_name = format!(
            r"\\.\pipe\clashT.interrupt-test.{}.{}",
            std::process::id(),
            uuid::Uuid::new_v4()
        );
        let pipe_name: Vec<u16> = pipe_name.encode_utf16().chain(Some(0)).collect();
        let server_handle = unsafe {
            CreateNamedPipeW(
                pipe_name.as_ptr(),
                PIPE_ACCESS_DUPLEX,
                PIPE_TYPE_MESSAGE | PIPE_READMODE_BYTE | PIPE_WAIT,
                1,
                4096,
                4096,
                0,
                std::ptr::null(),
            )
        };
        assert_ne!(server_handle, INVALID_HANDLE_VALUE);
        let server = unsafe { File::from_raw_handle(server_handle as RawHandle) };
        let active_pipe = Arc::new(super::ActiveServerPipe::default());
        let server_active_pipe = Arc::clone(&active_pipe);
        let (flush_started_tx, flush_started_rx) = mpsc::channel();
        let (flush_result_tx, flush_result_rx) = mpsc::channel();
        let server_thread = thread::spawn(move || {
            let _registration = server_active_pipe.register(&server).unwrap();
            let server_handle = server.as_raw_handle();
            let mut server = server;
            let connected = unsafe { ConnectNamedPipe(server_handle, std::ptr::null_mut()) };
            assert!(connected != 0 || unsafe { GetLastError() } == ERROR_PIPE_CONNECTED);
            let response = clasht_tun_protocol::encode_frame(b"ready").unwrap();
            server.write_all(&response).unwrap();
            flush_started_tx.send(()).unwrap();
            flush_result_tx
                .send(super::flush_pipe_response(&server))
                .unwrap();
        });

        let client_handle = unsafe {
            CreateFileW(
                pipe_name.as_ptr(),
                FILE_GENERIC_READ | FILE_GENERIC_WRITE,
                0,
                std::ptr::null(),
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                std::ptr::null_mut(),
            )
        };
        assert_ne!(client_handle, INVALID_HANDLE_VALUE);
        let client = unsafe { File::from_raw_handle(client_handle as RawHandle) };
        flush_started_rx
            .recv_timeout(Duration::from_secs(1))
            .unwrap();

        active_pipe.interrupt();

        let _flush_result = flush_result_rx
            .recv_timeout(Duration::from_secs(1))
            .expect("active pipe interruption must unblock the server flush");
        drop(client);
        server_thread.join().unwrap();
    }
}
