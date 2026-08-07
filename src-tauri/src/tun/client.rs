use std::path::Path;

use base64::{engine::general_purpose::STANDARD, Engine};
#[cfg(windows)]
use std::path::PathBuf;

use clasht_tun_protocol::{
    decode_frame, encode_frame, sign_request, verify_response, AuthenticatedResponse,
    ServiceStatus, StopReason, TunRequest, TunResponse, PROTOCOL_VERSION,
};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::error::AppError;

pub(crate) trait TunServiceControl: Send {
    #[allow(dead_code)] // Owner claiming uses this handshake when the Task 5 orchestrator is wired.
    fn get_status(&mut self) -> Result<ServiceStatus, AppError>;
    fn start(&mut self, config_path: &Path) -> Result<ServiceStatus, AppError>;
    fn reload(&mut self, config_path: &Path) -> Result<ServiceStatus, AppError>;
    fn stop(&mut self, reason: StopReason) -> Result<ServiceStatus, AppError>;
    fn repair_network_state(&mut self) -> Result<ServiceStatus, AppError>;
    fn install_routing_bundle(
        &mut self,
        bundle: &[u8],
        version: &str,
        manifest_signature: &str,
        allow_downgrade: bool,
    ) -> Result<ServiceStatus, AppError>;
}

trait TunTransport: Send {
    fn exchange(&mut self, request: &[u8]) -> Result<Vec<u8>, AppError>;
}

pub(crate) struct TunServiceClient {
    secret: [u8; 32],
    transport: Box<dyn TunTransport>,
}

impl TunServiceClient {
    pub(crate) fn unavailable() -> Self {
        Self {
            secret: [0; 32],
            transport: Box::new(UnavailableTransport),
        }
    }

    #[cfg(windows)]
    pub(crate) fn current_machine() -> Result<Self, AppError> {
        let secret_path = program_data_path()?
            .join(clasht_tun_protocol::SERVICE_DATA_DIRECTORY)
            .join(clasht_tun_protocol::IPC_SECRET_FILE);
        let secret = read_secret(&secret_path)?;
        Ok(Self {
            secret,
            transport: Box::new(WindowsPipeTransport),
        })
    }

    #[cfg(not(windows))]
    pub(crate) fn current_machine() -> Result<Self, AppError> {
        Err(AppError::TunServiceUnavailable)
    }

    #[cfg(test)]
    fn with_transport(secret: [u8; 32], transport: impl TunTransport + 'static) -> Self {
        Self {
            secret,
            transport: Box::new(transport),
        }
    }

    fn request(&mut self, body: TunRequest) -> Result<TunResponse, AppError> {
        let request_id = Uuid::new_v4();
        let mut nonce = [0_u8; 16];
        getrandom::fill(&mut nonce).map_err(|_| AppError::TunServiceUnavailable)?;
        let request = sign_request(&self.secret, request_id, nonce, body)
            .map_err(|_| AppError::TunServiceProtocolInvalid)?;
        let payload =
            serde_json::to_vec(&request).map_err(|_| AppError::TunServiceProtocolInvalid)?;
        let frame = encode_frame(&payload).map_err(|_| AppError::TunServiceProtocolInvalid)?;
        let response = self.transport.exchange(&frame)?;
        let payload = decode_frame(&response).map_err(|_| AppError::TunServiceProtocolInvalid)?;
        let response: AuthenticatedResponse =
            serde_json::from_slice(payload).map_err(|_| AppError::TunServiceProtocolInvalid)?;
        verify_response(&self.secret, &response)
            .map_err(|_| AppError::TunServiceProtocolInvalid)?;
        if response.request_id != request_id {
            return Err(AppError::TunServiceProtocolInvalid);
        }
        Ok(response.body)
    }

    fn operation_status(&mut self, body: TunRequest) -> Result<ServiceStatus, AppError> {
        match self.request(body)? {
            TunResponse::Completed(status) if status.protocol_version == PROTOCOL_VERSION => {
                Ok(status)
            }
            TunResponse::Rejected { code } => Err(map_service_error(code)),
            TunResponse::Accepted { .. } => Err(AppError::TunServiceRejected),
            TunResponse::Status(_) | TunResponse::Completed(_) => {
                Err(AppError::TunServiceProtocolInvalid)
            }
        }
    }

    fn config_request(
        &mut self,
        config_path: &Path,
        reload: bool,
    ) -> Result<ServiceStatus, AppError> {
        let config = std::fs::read(config_path)?;
        let config_sha256 = Sha256::digest(&config).into();
        let body = if reload {
            TunRequest::ReloadTun {
                config,
                config_sha256,
            }
        } else {
            TunRequest::StartTun {
                config,
                config_sha256,
            }
        };
        self.operation_status(body)
    }
}

impl TunServiceControl for TunServiceClient {
    fn get_status(&mut self) -> Result<ServiceStatus, AppError> {
        match self.request(TunRequest::GetStatus)? {
            TunResponse::Status(status) if status.protocol_version == PROTOCOL_VERSION => {
                Ok(status)
            }
            TunResponse::Rejected { code } => Err(map_service_error(code)),
            _ => Err(AppError::TunServiceProtocolInvalid),
        }
    }

    fn start(&mut self, config_path: &Path) -> Result<ServiceStatus, AppError> {
        self.config_request(config_path, false)
    }

    fn reload(&mut self, config_path: &Path) -> Result<ServiceStatus, AppError> {
        self.config_request(config_path, true)
    }

    fn stop(&mut self, reason: StopReason) -> Result<ServiceStatus, AppError> {
        self.operation_status(TunRequest::StopTun { reason })
    }

    fn repair_network_state(&mut self) -> Result<ServiceStatus, AppError> {
        self.operation_status(TunRequest::RepairNetworkState)
    }

    fn install_routing_bundle(
        &mut self,
        bundle: &[u8],
        version: &str,
        manifest_signature: &str,
        allow_downgrade: bool,
    ) -> Result<ServiceStatus, AppError> {
        if bundle.is_empty() || bundle.len() > clasht_tun_protocol::MAX_ROUTING_BUNDLE_BYTES {
            return Err(AppError::RoutingAssetsInvalid);
        }
        self.operation_status(TunRequest::InstallRoutingBundle {
            bundle_base64: STANDARD.encode(bundle),
            bundle_sha256: Sha256::digest(bundle).into(),
            version: version.to_owned(),
            manifest_signature: manifest_signature.to_owned(),
            allow_downgrade,
        })
    }
}

fn map_service_error(code: clasht_tun_protocol::ServiceErrorCode) -> AppError {
    use clasht_tun_protocol::ServiceErrorCode;

    match code {
        ServiceErrorCode::AuthenticationFailed | ServiceErrorCode::ProtocolMismatch => {
            AppError::TunServiceProtocolInvalid
        }
        ServiceErrorCode::InvalidConfig => {
            AppError::CoreConfigTestFailed("the TUN service rejected the configuration".to_string())
        }
        ServiceErrorCode::CoreStartFailed => AppError::CoreLaunchFailed,
        ServiceErrorCode::CoreStopFailed => AppError::CoreStopFailed,
        ServiceErrorCode::NetworkCleanupFailed | ServiceErrorCode::RecoveryRequired => {
            AppError::TunRecoveryRequired
        }
        ServiceErrorCode::RoutingAssetsInvalid => AppError::RoutingAssetsInvalid,
        ServiceErrorCode::RoutingAssetsVersionMismatch => AppError::RoutingAssetsVersionMismatch,
    }
}

struct UnavailableTransport;

impl TunTransport for UnavailableTransport {
    fn exchange(&mut self, _request: &[u8]) -> Result<Vec<u8>, AppError> {
        Err(AppError::TunServiceUnavailable)
    }
}

#[cfg(windows)]
struct WindowsPipeTransport;

#[cfg(windows)]
impl TunTransport for WindowsPipeTransport {
    fn exchange(&mut self, request: &[u8]) -> Result<Vec<u8>, AppError> {
        use std::{
            fs::File,
            io::Write,
            os::windows::io::{FromRawHandle, RawHandle},
        };
        use windows_sys::Win32::{
            Foundation::INVALID_HANDLE_VALUE,
            Storage::FileSystem::{
                CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_GENERIC_READ, FILE_GENERIC_WRITE,
                OPEN_EXISTING,
            },
            System::Pipes::WaitNamedPipeW,
        };

        ensure_service_running()?;
        let pipe_name = wide(clasht_tun_protocol::PIPE_NAME);
        if unsafe { WaitNamedPipeW(pipe_name.as_ptr(), 5_000) } == 0 {
            return Err(AppError::TunServiceUnavailable);
        }
        let handle = unsafe {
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
        if handle == INVALID_HANDLE_VALUE {
            return Err(AppError::TunServiceUnavailable);
        }
        let mut pipe = unsafe { File::from_raw_handle(handle as RawHandle) };
        pipe.write_all(request)
            .map_err(|_| AppError::TunServiceUnavailable)?;
        pipe.flush().map_err(|_| AppError::TunServiceUnavailable)?;
        read_frame_with_timeout(&mut pipe)
    }
}

#[cfg(windows)]
pub(crate) fn stop_background_service() -> Result<(), AppError> {
    use std::{
        mem::size_of,
        thread,
        time::{Duration, Instant},
    };
    use windows_sys::Win32::System::Services::{
        CloseServiceHandle, ControlService, OpenSCManagerW, OpenServiceW, QueryServiceStatusEx,
        SC_MANAGER_CONNECT, SC_STATUS_PROCESS_INFO, SERVICE_CONTROL_STOP, SERVICE_QUERY_STATUS,
        SERVICE_RUNNING, SERVICE_START_PENDING, SERVICE_STATUS, SERVICE_STATUS_PROCESS,
        SERVICE_STOP, SERVICE_STOPPED, SERVICE_STOP_PENDING,
    };

    struct ServiceHandle(windows_sys::Win32::System::Services::SC_HANDLE);
    impl Drop for ServiceHandle {
        fn drop(&mut self) {
            unsafe { CloseServiceHandle(self.0) };
        }
    }

    let manager = unsafe { OpenSCManagerW(std::ptr::null(), std::ptr::null(), SC_MANAGER_CONNECT) };
    if manager.is_null() {
        return Err(AppError::TunServiceUnavailable);
    }
    let manager = ServiceHandle(manager);
    let service_name = wide("clashTService");
    let service = unsafe {
        OpenServiceW(
            manager.0,
            service_name.as_ptr(),
            SERVICE_QUERY_STATUS | SERVICE_STOP,
        )
    };
    if service.is_null() {
        return Err(AppError::TunServiceUnavailable);
    }
    let service = ServiceHandle(service);
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut stop_requested = false;
    loop {
        let mut status = SERVICE_STATUS_PROCESS::default();
        let mut needed = 0;
        if unsafe {
            QueryServiceStatusEx(
                service.0,
                SC_STATUS_PROCESS_INFO,
                (&mut status as *mut SERVICE_STATUS_PROCESS).cast(),
                size_of::<SERVICE_STATUS_PROCESS>() as u32,
                &mut needed,
            )
        } == 0
        {
            return Err(AppError::TunServiceUnavailable);
        }
        match status.dwCurrentState {
            SERVICE_STOPPED => return Ok(()),
            SERVICE_RUNNING if !stop_requested => {
                let mut control_status = SERVICE_STATUS::default();
                if unsafe { ControlService(service.0, SERVICE_CONTROL_STOP, &mut control_status) }
                    == 0
                {
                    return Err(AppError::TunServiceUnavailable);
                }
                stop_requested = true;
            }
            SERVICE_START_PENDING | SERVICE_STOP_PENDING | SERVICE_RUNNING => {}
            _ => return Err(AppError::TunServiceUnavailable),
        }
        if Instant::now() >= deadline {
            return Err(AppError::TunServiceUnavailable);
        }
        thread::sleep(Duration::from_millis(100));
    }
}

#[cfg(not(windows))]
pub(crate) fn stop_background_service() -> Result<(), AppError> {
    Ok(())
}

#[cfg(windows)]
fn ensure_service_running() -> Result<(), AppError> {
    use std::{
        mem::size_of,
        thread,
        time::{Duration, Instant},
    };
    use windows_sys::Win32::System::Services::{
        CloseServiceHandle, OpenSCManagerW, OpenServiceW, QueryServiceStatusEx, StartServiceW,
        SC_MANAGER_CONNECT, SC_STATUS_PROCESS_INFO, SERVICE_QUERY_STATUS, SERVICE_RUNNING,
        SERVICE_START, SERVICE_START_PENDING, SERVICE_STATUS_PROCESS, SERVICE_STOPPED,
        SERVICE_STOP_PENDING,
    };

    struct ServiceHandle(windows_sys::Win32::System::Services::SC_HANDLE);
    impl Drop for ServiceHandle {
        fn drop(&mut self) {
            unsafe { CloseServiceHandle(self.0) };
        }
    }

    let manager = unsafe { OpenSCManagerW(std::ptr::null(), std::ptr::null(), SC_MANAGER_CONNECT) };
    if manager.is_null() {
        return Err(AppError::TunServiceUnavailable);
    }
    let manager = ServiceHandle(manager);
    let service_name = wide("clashTService");
    let service = unsafe {
        OpenServiceW(
            manager.0,
            service_name.as_ptr(),
            SERVICE_QUERY_STATUS | SERVICE_START,
        )
    };
    if service.is_null() {
        return Err(AppError::TunServiceUnavailable);
    }
    let service = ServiceHandle(service);
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut start_requested = false;
    loop {
        let mut status = SERVICE_STATUS_PROCESS::default();
        let mut needed = 0;
        if unsafe {
            QueryServiceStatusEx(
                service.0,
                SC_STATUS_PROCESS_INFO,
                (&mut status as *mut SERVICE_STATUS_PROCESS).cast(),
                size_of::<SERVICE_STATUS_PROCESS>() as u32,
                &mut needed,
            )
        } == 0
        {
            return Err(AppError::TunServiceUnavailable);
        }
        match status.dwCurrentState {
            SERVICE_RUNNING => return Ok(()),
            SERVICE_STOPPED if !start_requested => {
                if unsafe { StartServiceW(service.0, 0, std::ptr::null()) } == 0 {
                    return Err(AppError::TunServiceUnavailable);
                }
                start_requested = true;
            }
            SERVICE_START_PENDING | SERVICE_STOP_PENDING => {}
            _ => return Err(AppError::TunServiceUnavailable),
        }
        if Instant::now() >= deadline {
            return Err(AppError::TunServiceUnavailable);
        }
        thread::sleep(Duration::from_millis(50));
    }
}

#[cfg(windows)]
fn read_frame_with_timeout(reader: &mut std::fs::File) -> Result<Vec<u8>, AppError> {
    use std::{
        io::Read,
        os::windows::io::AsRawHandle,
        thread,
        time::{Duration, Instant},
    };

    use clasht_tun_protocol::{IPC_REQUEST_TIMEOUT, MAX_FRAME_BYTES};
    use windows_sys::Win32::System::Pipes::PeekNamedPipe;

    fn wait_for_bytes(
        reader: &std::fs::File,
        minimum: usize,
        deadline: Instant,
    ) -> Result<(), AppError> {
        loop {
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
                return Err(AppError::TunServiceUnavailable);
            }
            if available as usize >= minimum {
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err(AppError::TunServiceUnavailable);
            }
            thread::sleep(Duration::from_millis(10));
        }
    }

    let deadline = Instant::now() + IPC_REQUEST_TIMEOUT;
    wait_for_bytes(reader, 4, deadline)?;
    let mut prefix = [0_u8; 4];
    reader
        .read_exact(&mut prefix)
        .map_err(|_| AppError::TunServiceProtocolInvalid)?;
    let length = u32::from_le_bytes(prefix) as usize;
    if length > MAX_FRAME_BYTES {
        return Err(AppError::TunServiceProtocolInvalid);
    }
    let mut frame = vec![0_u8; 4 + length];
    frame[..4].copy_from_slice(&prefix);
    wait_for_bytes(reader, length, deadline)?;
    reader
        .read_exact(&mut frame[4..])
        .map_err(|_| AppError::TunServiceProtocolInvalid)?;
    Ok(frame)
}

#[cfg(windows)]
fn program_data_path() -> Result<PathBuf, AppError> {
    use windows_sys::Win32::{System::Com::CoTaskMemFree, UI::Shell};

    let mut raw = std::ptr::null_mut();
    let result = unsafe {
        Shell::SHGetKnownFolderPath(
            &Shell::FOLDERID_ProgramData,
            0,
            std::ptr::null_mut(),
            &mut raw,
        )
    };
    if result < 0 || raw.is_null() {
        return Err(AppError::TunServiceUnavailable);
    }
    let mut length = 0;
    while unsafe { *raw.add(length) } != 0 {
        length += 1;
    }
    let path = PathBuf::from(String::from_utf16_lossy(unsafe {
        std::slice::from_raw_parts(raw, length)
    }));
    unsafe { CoTaskMemFree(raw.cast()) };
    if !path.is_absolute() {
        return Err(AppError::TunServiceUnavailable);
    }
    Ok(path)
}

#[cfg(windows)]
fn read_secret(path: &Path) -> Result<[u8; 32], AppError> {
    use std::{fs::File, io::Read};

    let mut file = File::open(path).map_err(|_| AppError::TunServiceUnavailable)?;
    let metadata = file
        .metadata()
        .map_err(|_| AppError::TunServiceUnavailable)?;
    if !metadata.is_file() || metadata.len() != 32 {
        return Err(AppError::TunServiceProtocolInvalid);
    }
    let mut secret = [0_u8; 32];
    file.read_exact(&mut secret)
        .map_err(|_| AppError::TunServiceProtocolInvalid)?;
    Ok(secret)
}

#[cfg(windows)]
fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(Some(0)).collect()
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use clasht_tun_protocol::{
        decode_frame, encode_frame, sign_response, verify_request, AuthenticatedRequest,
        ServicePhase, ServiceStatus, TunResponse, PROTOCOL_VERSION,
    };

    use super::*;

    const SECRET: [u8; 32] = [0x45; 32];

    struct ReplyTransport {
        replies: VecDeque<TunResponse>,
    }

    impl TunTransport for ReplyTransport {
        fn exchange(&mut self, request: &[u8]) -> Result<Vec<u8>, AppError> {
            let request: AuthenticatedRequest = serde_json::from_slice(
                decode_frame(request).map_err(|_| AppError::TunServiceProtocolInvalid)?,
            )
            .map_err(|_| AppError::TunServiceProtocolInvalid)?;
            verify_request(&SECRET, &request).map_err(|_| AppError::TunServiceProtocolInvalid)?;
            let response = sign_response(
                &SECRET,
                request.request_id,
                [0x99; 16],
                self.replies.pop_front().unwrap(),
            )
            .unwrap();
            encode_frame(&serde_json::to_vec(&response).unwrap())
                .map_err(|_| AppError::TunServiceProtocolInvalid)
        }
    }

    fn status(phase: ServicePhase) -> ServiceStatus {
        ServiceStatus {
            protocol_version: PROTOCOL_VERSION,
            service_version: "0.1.0-1".into(),
            core_version: "1.19.27".into(),
            routing_assets_version: "2026-08-06.0728".into(),
            phase,
            active_lease: None,
            recovery_attempts: 0,
        }
    }

    #[test]
    fn authenticates_and_correlates_service_responses() {
        let mut client = TunServiceClient::with_transport(
            SECRET,
            ReplyTransport {
                replies: VecDeque::from([TunResponse::Status(status(ServicePhase::Running))]),
            },
        );

        assert_eq!(client.get_status().unwrap().phase, ServicePhase::Running);
    }

    #[test]
    fn unavailable_transport_is_reported_without_falling_back_to_local_core() {
        let mut client = TunServiceClient::unavailable();
        assert!(matches!(
            client.get_status(),
            Err(AppError::TunServiceUnavailable)
        ));
    }

    #[test]
    fn stable_service_rejections_preserve_recovery_semantics() {
        let mut client = TunServiceClient::with_transport(
            SECRET,
            ReplyTransport {
                replies: VecDeque::from([TunResponse::Rejected {
                    code: clasht_tun_protocol::ServiceErrorCode::NetworkCleanupFailed,
                }]),
            },
        );
        assert!(matches!(
            client.get_status(),
            Err(AppError::TunRecoveryRequired)
        ));
    }
}
