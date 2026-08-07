use std::{fs::File, io::Read, path::Path};

use sha2::{Digest, Sha256};
use thiserror::Error;

pub const SERVICE_NAME: &str = crate::security::TUN_SERVICE_NAME;
pub const SERVICE_DISPLAY_NAME: &str = "clashT Experimental TUN Service";
const INSTALL_DIRECTORY_NAME: &str = "clashT";
const SERVICE_FILE_NAME: &str = "clasht-service.exe";
const MIHOMO_FILE_NAME: &str = "mihomo.exe";
const MIHOMO_SIZE: u64 = 47_169_024;
const MIHOMO_SHA256: &str = "77F8DEE03001916C2B7C28C3094690BC5F78F0E8C2187F1488073214417DC44D";
pub const ROUTING_ASSETS_VERSION: &str = "2026-08-06.0728";
pub(crate) const ROUTING_ASSETS: [(&str, u64, &str); 2] = [
    (
        "GeoSite.dat",
        4_237_657,
        "F4611AA2837CCB935F4126999C6FBEC67C0CBFBE846D46C50A2C42830324BFD2",
    ),
    (
        "Country.mmdb",
        7_903_639,
        "80A846466123B76373BB2E9DA1D27708A0C87E795D4650F60F82C7D179C8C9D0",
    ),
];

#[cfg(windows)]
pub fn verified_mihomo_current() -> Result<std::path::PathBuf, InstallerError> {
    let service_executable =
        std::env::current_exe().map_err(|_| InstallerError::UnsafeInstallPath)?;
    let program_files = program_files_path()?;
    validate_install_layout(&service_executable, &program_files)?;
    let mihomo = service_executable.with_file_name(MIHOMO_FILE_NAME);
    verify_asset(&mihomo, MIHOMO_SIZE, MIHOMO_SHA256)?;
    Ok(mihomo)
}

#[cfg(windows)]
pub fn provision_routing_assets_current(runtime_dir: &Path) -> Result<(), InstallerError> {
    let service_executable =
        std::env::current_exe().map_err(|_| InstallerError::UnsafeInstallPath)?;
    let program_files = program_files_path()?;
    validate_install_layout(&service_executable, &program_files)?;
    let source_dir = service_executable
        .parent()
        .ok_or(InstallerError::UnsafeInstallPath)?
        .join("routing");
    for (filename, size, sha256) in ROUTING_ASSETS {
        let source = source_dir.join(filename);
        verify_asset(&source, size, sha256)?;
        provision_verified_asset(&source, &runtime_dir.join(filename), size, sha256)?;
    }
    std::fs::write(runtime_dir.join("routing-version"), ROUTING_ASSETS_VERSION)
        .map_err(|_| InstallerError::AssetUnavailable)
}

fn provision_verified_asset(
    source: &Path,
    destination: &Path,
    size: u64,
    sha256: &str,
) -> Result<(), InstallerError> {
    if verify_asset(destination, size, sha256).is_ok() {
        return Ok(());
    }
    let temporary = destination.with_extension("new");
    let previous = destination.with_extension("previous");
    let _ = std::fs::remove_file(&temporary);
    std::fs::copy(source, &temporary).map_err(|_| InstallerError::AssetUnavailable)?;
    verify_asset(&temporary, size, sha256)?;
    if destination.exists() {
        let _ = std::fs::remove_file(&previous);
        std::fs::rename(destination, &previous).map_err(|_| InstallerError::AssetUnavailable)?;
    }
    if let Err(error) = std::fs::rename(&temporary, destination) {
        if previous.exists() {
            let _ = std::fs::rename(&previous, destination);
        }
        return Err(InstallerError::Backend(error.to_string()));
    }
    Ok(())
}

#[cfg(windows)]
fn program_files_path() -> Result<std::path::PathBuf, InstallerError> {
    use windows_sys::Win32::{System::Com::CoTaskMemFree, UI::Shell};

    let mut raw = std::ptr::null_mut();
    let result = unsafe {
        Shell::SHGetKnownFolderPath(
            &Shell::FOLDERID_ProgramFiles,
            0,
            std::ptr::null_mut(),
            &mut raw,
        )
    };
    if result < 0 || raw.is_null() {
        return Err(InstallerError::UnsafeInstallPath);
    }
    let mut length = 0;
    while unsafe { *raw.add(length) } != 0 {
        length += 1;
    }
    let path = std::path::PathBuf::from(String::from_utf16_lossy(unsafe {
        std::slice::from_raw_parts(raw, length)
    }));
    unsafe { CoTaskMemFree(raw.cast()) };
    if path.is_absolute() {
        Ok(path)
    } else {
        Err(InstallerError::UnsafeInstallPath)
    }
}

#[derive(Debug, Eq, Error, PartialEq)]
pub enum InstallerError {
    #[error("the service executable is outside the fixed Program Files layout")]
    UnsafeInstallPath,
    #[error("a required TUN asset is missing or unreadable")]
    AssetUnavailable,
    #[error("a required TUN asset size does not match the manifest")]
    AssetSizeMismatch,
    #[error("a required TUN asset SHA-256 does not match the manifest")]
    AssetHashMismatch,
    #[error("Windows service installation failed: {0}")]
    Backend(String),
    #[error("privileged service data provisioning failed")]
    Provisioning,
    #[error("a registered user SID is required for service installation")]
    MissingRegisteredUserSid,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InstallAction {
    CreateService,
    ConfigureService,
    ProvisionServiceData,
    RemoveService,
}

pub trait InstallBackend {
    fn create_service(&mut self) -> Result<(), InstallerError>;
    fn configure_service(&mut self) -> Result<(), InstallerError>;
    fn provision_service_data(&mut self) -> Result<(), InstallerError>;
    fn remove_service(&mut self) -> Result<(), InstallerError>;
}

pub trait RepairBackend {
    fn prepare_security(&mut self) -> Result<(), InstallerError>;
    fn provision_service_data(&mut self) -> Result<(), InstallerError>;
    fn rollback_service_data(&mut self) -> Result<(), InstallerError>;
    fn commit_version(&mut self) -> Result<(), InstallerError>;
}

pub trait UninstallBackend {
    fn stop_service(&mut self) -> Result<(), InstallerError>;
    fn repair_network_state(&mut self) -> Result<(), InstallerError>;
    fn delete_service(&mut self) -> Result<(), InstallerError>;
    fn remove_managed_data(&mut self) -> Result<(), InstallerError>;
}

pub fn install_transaction(backend: &mut impl InstallBackend) -> Result<(), InstallerError> {
    backend.create_service()?;
    if let Err(error) = backend
        .configure_service()
        .and_then(|()| backend.provision_service_data())
    {
        // 新服务只有在全部 SCM 安全属性写入后才算提交；配置失败必须撤销注册，交由外层安装器回滚文件。
        return match backend.remove_service() {
            Ok(()) => Err(error),
            Err(rollback) => Err(InstallerError::Backend(format!(
                "{error}; rollback failed: {rollback}"
            ))),
        };
    }
    Ok(())
}

pub fn repair_transaction(backend: &mut impl RepairBackend) -> Result<(), InstallerError> {
    // 先完成不改变 ImagePath 的安全配置，最后用单次 ChangeServiceConfig 提交新版本；提交失败时旧版本仍可启动。
    backend.prepare_security()?;
    backend.provision_service_data()?;
    if let Err(error) = backend.commit_version() {
        return match backend.rollback_service_data() {
            Ok(()) => Err(error),
            Err(rollback) => Err(InstallerError::Backend(format!(
                "{error}; service data rollback failed: {rollback}"
            ))),
        };
    }
    Ok(())
}

pub fn uninstall_transaction(backend: &mut impl UninstallBackend) -> Result<(), InstallerError> {
    backend.stop_service()?;
    backend.repair_network_state()?;
    backend.delete_service()?;
    backend.remove_managed_data()
}

pub fn validate_install_layout(
    service_executable: &Path,
    program_files: &Path,
) -> Result<(), InstallerError> {
    let expected = program_files
        .join(INSTALL_DIRECTORY_NAME)
        .join(SERVICE_FILE_NAME);
    let actual = service_executable.to_string_lossy().replace('/', "\\");
    let expected = expected.to_string_lossy().replace('/', "\\");
    if actual.eq_ignore_ascii_case(&expected) {
        Ok(())
    } else {
        Err(InstallerError::UnsafeInstallPath)
    }
}

pub fn verify_asset(
    path: &Path,
    expected_size: u64,
    expected_sha256: &str,
) -> Result<(), InstallerError> {
    let metadata = std::fs::symlink_metadata(path).map_err(|_| InstallerError::AssetUnavailable)?;
    if !metadata.is_file() || metadata.file_type().is_symlink() {
        return Err(InstallerError::AssetUnavailable);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(InstallerError::AssetUnavailable);
        }
    }
    if metadata.len() != expected_size {
        return Err(InstallerError::AssetSizeMismatch);
    }
    let mut file = File::open(path).map_err(|_| InstallerError::AssetUnavailable)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|_| InstallerError::AssetUnavailable)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    let actual = format!("{:X}", hasher.finalize());
    if actual.eq_ignore_ascii_case(expected_sha256) {
        Ok(())
    } else {
        Err(InstallerError::AssetHashMismatch)
    }
}

#[cfg(windows)]
pub fn install_current() -> Result<(), InstallerError> {
    Err(InstallerError::MissingRegisteredUserSid)
}

#[cfg(windows)]
pub fn install_current_for_user(registered_user_sid: &str) -> Result<(), InstallerError> {
    install_current_with_user(registered_user_sid, false)
}

#[cfg(windows)]
fn install_current_with_user(
    registered_user_sid: &str,
    retain_install_receipt: bool,
) -> Result<(), InstallerError> {
    crate::security::validate_registered_user_account_sid(registered_user_sid)
        .map_err(|_| InstallerError::Provisioning)?;
    let executable = std::env::current_exe().map_err(|_| InstallerError::UnsafeInstallPath)?;
    let program_files = program_files_path()?;
    validate_install_layout(&executable, &program_files)?;
    let mihomo = executable.with_file_name(MIHOMO_FILE_NAME);
    verify_asset(&mihomo, MIHOMO_SIZE, MIHOMO_SHA256)?;
    verify_routing_assets_next_to(&executable)?;
    let mut backend = WindowsInstallBackend::new(
        executable,
        registered_user_sid.to_owned(),
        retain_install_receipt,
    )?;
    install_transaction(&mut backend)
}

#[cfg(windows)]
pub fn repair_current() -> Result<(), InstallerError> {
    Err(InstallerError::MissingRegisteredUserSid)
}

#[cfg(windows)]
pub fn repair_current_for_user(registered_user_sid: &str) -> Result<(), InstallerError> {
    repair_current_with_user(registered_user_sid, false)
}

#[cfg(windows)]
pub fn repair_current_for_msi(registered_user_sid: &str) -> Result<(), InstallerError> {
    repair_current_with_user(registered_user_sid, true)
}

#[cfg(windows)]
fn repair_current_with_user(
    registered_user_sid: &str,
    retain_new_install_receipt: bool,
) -> Result<(), InstallerError> {
    use windows_service::{
        service::ServiceAccess,
        service_manager::{ServiceManager, ServiceManagerAccess},
    };

    crate::security::validate_registered_user_account_sid(registered_user_sid)
        .map_err(|_| InstallerError::Provisioning)?;
    let executable = std::env::current_exe().map_err(|_| InstallerError::UnsafeInstallPath)?;
    let program_files = program_files_path()?;
    validate_install_layout(&executable, &program_files)?;
    verify_asset(
        &executable.with_file_name(MIHOMO_FILE_NAME),
        MIHOMO_SIZE,
        MIHOMO_SHA256,
    )?;
    verify_routing_assets_next_to(&executable)?;

    let manager = ServiceManager::local_computer(
        None::<&str>,
        ServiceManagerAccess::CONNECT | ServiceManagerAccess::CREATE_SERVICE,
    )
    .map_err(backend_error)?;
    match manager.open_service(
        SERVICE_NAME,
        ServiceAccess::CHANGE_CONFIG | ServiceAccess::QUERY_CONFIG | ServiceAccess::WRITE_DAC,
    ) {
        Ok(service) => {
            let mut backend = WindowsRepairBackend {
                service,
                info: service_info(executable),
                registered_user_sid: registered_user_sid.to_owned(),
                provision_receipt: None,
            };
            repair_transaction(&mut backend)
        }
        Err(error) if service_is_missing(&error) => {
            install_current_with_user(registered_user_sid, retain_new_install_receipt)
        }
        Err(error) => Err(backend_error(error)),
    }
}

fn verify_routing_assets_next_to(executable: &Path) -> Result<(), InstallerError> {
    let directory = executable
        .parent()
        .ok_or(InstallerError::UnsafeInstallPath)?
        .join("routing");
    for (filename, size, sha256) in ROUTING_ASSETS {
        verify_asset(&directory.join(filename), size, sha256)?;
    }
    Ok(())
}

#[cfg(windows)]
pub fn commit_msi_install_current() -> Result<(), InstallerError> {
    crate::provision::commit_installer_receipt_current_machine()
        .map_err(|_| InstallerError::Provisioning)
}

#[cfg(windows)]
pub fn rollback_msi_install_current() -> Result<(), InstallerError> {
    uninstall_current()?;
    crate::provision::rollback_installer_receipt_current_machine()
        .map_err(|_| InstallerError::Provisioning)
}

#[cfg(windows)]
pub fn uninstall_current() -> Result<(), InstallerError> {
    use windows_service::{
        service::ServiceAccess,
        service_manager::{ServiceManager, ServiceManagerAccess},
    };

    let manager = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)
        .map_err(backend_error)?;
    let service = match manager.open_service(
        SERVICE_NAME,
        ServiceAccess::DELETE | ServiceAccess::QUERY_STATUS | ServiceAccess::STOP,
    ) {
        Ok(service) => Ok(Some(service)),
        Err(error) if service_is_missing(&error) => Ok(None),
        Err(error) => Err(backend_error(error)),
    }?;
    let paths =
        crate::provision::current_machine_paths().map_err(|_| InstallerError::Provisioning)?;
    uninstall_transaction(&mut WindowsUninstallBackend { service, paths })
}

#[cfg(windows)]
struct WindowsUninstallBackend {
    service: Option<windows_service::service::Service>,
    paths: crate::provision::ServiceDataPaths,
}

#[cfg(windows)]
impl UninstallBackend for WindowsUninstallBackend {
    fn stop_service(&mut self) -> Result<(), InstallerError> {
        use std::{
            thread,
            time::{Duration, Instant},
        };
        use windows_service::service::ServiceState;

        let Some(service) = self.service.as_ref() else {
            return Ok(());
        };
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut stop_sent = false;
        loop {
            let state = service.query_status().map_err(backend_error)?.current_state;
            match state {
                ServiceState::Stopped => return Ok(()),
                ServiceState::Running | ServiceState::Paused if !stop_sent => {
                    service.stop().map_err(backend_error)?;
                    stop_sent = true;
                }
                _ => {}
            }
            if Instant::now() >= deadline {
                return Err(InstallerError::Backend(
                    "service did not stop within the fixed uninstall timeout".into(),
                ));
            }
            thread::sleep(Duration::from_millis(100));
        }
    }

    fn repair_network_state(&mut self) -> Result<(), InstallerError> {
        let ledger = crate::ledger::LeaseLedger::new(self.paths.state.join("network-lease.json"));
        let Some(lease) = ledger.load().map_err(|_| InstallerError::Provisioning)? else {
            return Ok(());
        };
        crate::network::cleanup_windows_managed_objects(&lease.managed_objects)
            .map_err(|_| InstallerError::Provisioning)?;
        ledger
            .clear(lease.lease_id)
            .map_err(|_| InstallerError::Provisioning)
    }

    fn delete_service(&mut self) -> Result<(), InstallerError> {
        match self.service.take() {
            Some(service) => service.delete().map_err(backend_error),
            None => Ok(()),
        }
    }

    fn remove_managed_data(&mut self) -> Result<(), InstallerError> {
        crate::provision::remove_current_machine_managed_data()
            .map_err(|_| InstallerError::Provisioning)
    }
}

#[cfg(windows)]
struct WindowsInstallBackend {
    manager: windows_service::service_manager::ServiceManager,
    info: windows_service::service::ServiceInfo,
    service: Option<windows_service::service::Service>,
    registered_user_sid: String,
    retain_install_receipt: bool,
}

#[cfg(windows)]
struct WindowsRepairBackend {
    service: windows_service::service::Service,
    info: windows_service::service::ServiceInfo,
    registered_user_sid: String,
    provision_receipt: Option<crate::provision::ProvisionReceipt>,
}

#[cfg(windows)]
impl RepairBackend for WindowsRepairBackend {
    fn prepare_security(&mut self) -> Result<(), InstallerError> {
        configure_service(&self.service, &self.registered_user_sid)
    }

    fn provision_service_data(&mut self) -> Result<(), InstallerError> {
        self.provision_receipt = Some(provision_service_data(&self.registered_user_sid)?);
        Ok(())
    }

    fn rollback_service_data(&mut self) -> Result<(), InstallerError> {
        match self.provision_receipt.take() {
            Some(receipt) => receipt.rollback().map_err(|_| InstallerError::Provisioning),
            None => Ok(()),
        }
    }

    fn commit_version(&mut self) -> Result<(), InstallerError> {
        self.service
            .change_config(&self.info)
            .map_err(backend_error)
    }
}

#[cfg(windows)]
impl WindowsInstallBackend {
    fn new(
        executable: std::path::PathBuf,
        registered_user_sid: String,
        retain_install_receipt: bool,
    ) -> Result<Self, InstallerError> {
        use windows_service::service_manager::{ServiceManager, ServiceManagerAccess};
        let manager = ServiceManager::local_computer(
            None::<&str>,
            ServiceManagerAccess::CONNECT | ServiceManagerAccess::CREATE_SERVICE,
        )
        .map_err(backend_error)?;
        Ok(Self {
            manager,
            info: service_info(executable),
            service: None,
            registered_user_sid,
            retain_install_receipt,
        })
    }
}

#[cfg(windows)]
impl InstallBackend for WindowsInstallBackend {
    fn create_service(&mut self) -> Result<(), InstallerError> {
        use windows_service::service::ServiceAccess;
        let access =
            ServiceAccess::CHANGE_CONFIG | ServiceAccess::DELETE | ServiceAccess::WRITE_DAC;
        self.service = Some(
            self.manager
                .create_service(&self.info, access)
                .map_err(backend_error)?,
        );
        Ok(())
    }

    fn configure_service(&mut self) -> Result<(), InstallerError> {
        configure_service(
            self.service
                .as_ref()
                .ok_or_else(|| InstallerError::Backend("service was not created".into()))?,
            &self.registered_user_sid,
        )
    }

    fn provision_service_data(&mut self) -> Result<(), InstallerError> {
        let service_sid = crate::security::resolve_service_sid(SERVICE_NAME)
            .map_err(|_| InstallerError::Provisioning)?;
        let receipt =
            crate::provision::provision_current_machine(&self.registered_user_sid, &service_sid)
                .map_err(|_| InstallerError::Provisioning)?;
        if self.retain_install_receipt {
            receipt
                .retain_for_installer_rollback(&self.registered_user_sid, &service_sid)
                .map_err(|_| InstallerError::Provisioning)?;
        } else {
            receipt.commit();
        }
        Ok(())
    }

    fn remove_service(&mut self) -> Result<(), InstallerError> {
        self.service
            .as_ref()
            .ok_or_else(|| InstallerError::Backend("service was not created".into()))?
            .delete()
            .map_err(backend_error)
    }
}

#[cfg(windows)]
fn provision_service_data(
    registered_user_sid: &str,
) -> Result<crate::provision::ProvisionReceipt, InstallerError> {
    let service_sid = crate::security::resolve_service_sid(SERVICE_NAME)
        .map_err(|_| InstallerError::Provisioning)?;
    crate::provision::provision_current_machine(registered_user_sid, &service_sid)
        .map_err(|_| InstallerError::Provisioning)
}

#[cfg(windows)]
fn service_info(executable: std::path::PathBuf) -> windows_service::service::ServiceInfo {
    use std::ffi::OsString;
    use windows_service::service::{
        ServiceErrorControl, ServiceInfo, ServiceStartType, ServiceType,
    };
    ServiceInfo {
        name: OsString::from(SERVICE_NAME),
        display_name: OsString::from(SERVICE_DISPLAY_NAME),
        service_type: ServiceType::OWN_PROCESS,
        start_type: ServiceStartType::OnDemand,
        error_control: ServiceErrorControl::Normal,
        executable_path: executable,
        launch_arguments: vec![OsString::from("service")],
        dependencies: vec![],
        account_name: None,
        account_password: None,
    }
}

#[cfg(windows)]
const SERVICE_SID_TYPE: windows_service::service::ServiceSidType =
    windows_service::service::ServiceSidType::Unrestricted;

#[cfg(windows)]
fn configure_service(
    service: &windows_service::service::Service,
    registered_user_sid: &str,
) -> Result<(), InstallerError> {
    service
        .set_description("Provides the privileged boundary for clashT experimental TUN mode.")
        .map_err(backend_error)?;
    service
        .set_config_service_sid_info(SERVICE_SID_TYPE)
        .map_err(backend_error)?;
    crate::security::apply_service_control_dacl(service, registered_user_sid)
        .map_err(|error| InstallerError::Backend(error.to_string()))
}

#[cfg(windows)]
fn backend_error(error: windows_service::Error) -> InstallerError {
    InstallerError::Backend(error.to_string())
}

#[cfg(windows)]
fn service_is_missing(error: &windows_service::Error) -> bool {
    const ERROR_SERVICE_DOES_NOT_EXIST: i32 = 1060;
    matches!(
        error,
        windows_service::Error::Winapi(source)
            if source.raw_os_error() == Some(ERROR_SERVICE_DOES_NOT_EXIST)
    )
}

#[cfg(test)]
mod tests {
    use std::{fs, path::Path};

    use sha2::{Digest, Sha256};

    use super::{
        install_transaction, provision_verified_asset, repair_transaction, uninstall_transaction,
        validate_install_layout, verify_asset, InstallAction, InstallBackend, InstallerError,
        RepairBackend, UninstallBackend,
    };

    #[cfg(windows)]
    #[test]
    fn tun_service_sid_is_unrestricted_for_wintun_adapter_creation() {
        assert!(matches!(
            super::SERVICE_SID_TYPE,
            windows_service::service::ServiceSidType::Unrestricted
        ));
    }

    #[derive(Default)]
    struct FakeBackend {
        actions: Vec<InstallAction>,
        fail_configure: bool,
        fail_provision: bool,
    }

    impl InstallBackend for FakeBackend {
        fn create_service(&mut self) -> Result<(), InstallerError> {
            self.actions.push(InstallAction::CreateService);
            Ok(())
        }

        fn configure_service(&mut self) -> Result<(), InstallerError> {
            self.actions.push(InstallAction::ConfigureService);
            if self.fail_configure {
                Err(InstallerError::Backend("configuration failed".into()))
            } else {
                Ok(())
            }
        }

        fn provision_service_data(&mut self) -> Result<(), InstallerError> {
            self.actions.push(InstallAction::ProvisionServiceData);
            if self.fail_provision {
                Err(InstallerError::Provisioning)
            } else {
                Ok(())
            }
        }

        fn remove_service(&mut self) -> Result<(), InstallerError> {
            self.actions.push(InstallAction::RemoveService);
            Ok(())
        }
    }

    struct FakeRepairBackend {
        actions: Vec<&'static str>,
        active_version: &'static str,
        fail_commit: bool,
        fail_provision: bool,
    }

    impl RepairBackend for FakeRepairBackend {
        fn prepare_security(&mut self) -> Result<(), InstallerError> {
            self.actions.push("prepare_security");
            Ok(())
        }

        fn provision_service_data(&mut self) -> Result<(), InstallerError> {
            self.actions.push("provision_service_data");
            if self.fail_provision {
                Err(InstallerError::Provisioning)
            } else {
                Ok(())
            }
        }

        fn rollback_service_data(&mut self) -> Result<(), InstallerError> {
            self.actions.push("rollback_service_data");
            Ok(())
        }

        fn commit_version(&mut self) -> Result<(), InstallerError> {
            self.actions.push("commit_version");
            if self.fail_commit {
                Err(InstallerError::Backend("version commit failed".into()))
            } else {
                self.active_version = "new";
                Ok(())
            }
        }
    }

    #[derive(Default)]
    struct FakeUninstallBackend {
        actions: Vec<&'static str>,
        fail_at: Option<&'static str>,
    }

    impl FakeUninstallBackend {
        fn step(&mut self, action: &'static str) -> Result<(), InstallerError> {
            self.actions.push(action);
            if self.fail_at == Some(action) {
                Err(InstallerError::Provisioning)
            } else {
                Ok(())
            }
        }
    }

    impl UninstallBackend for FakeUninstallBackend {
        fn stop_service(&mut self) -> Result<(), InstallerError> {
            self.step("stop_service")
        }

        fn repair_network_state(&mut self) -> Result<(), InstallerError> {
            self.step("repair_network_state")
        }

        fn delete_service(&mut self) -> Result<(), InstallerError> {
            self.step("delete_service")
        }

        fn remove_managed_data(&mut self) -> Result<(), InstallerError> {
            self.step("remove_managed_data")
        }
    }

    #[test]
    fn uninstall_is_ordered_and_never_claims_success_after_cleanup_failure() {
        let expected = [
            "stop_service",
            "repair_network_state",
            "delete_service",
            "remove_managed_data",
        ];
        let mut backend = FakeUninstallBackend::default();
        uninstall_transaction(&mut backend).unwrap();
        assert_eq!(backend.actions, expected);

        for (index, action) in expected.into_iter().enumerate() {
            let mut backend = FakeUninstallBackend {
                fail_at: Some(action),
                ..FakeUninstallBackend::default()
            };
            assert_eq!(
                uninstall_transaction(&mut backend),
                Err(InstallerError::Provisioning)
            );
            assert_eq!(backend.actions, expected[..=index]);
        }
    }

    #[test]
    fn accepts_only_the_fixed_program_files_layout() {
        assert!(validate_install_layout(
            Path::new(r"C:\Program Files\clashT\clasht-service.exe"),
            Path::new(r"C:\Program Files")
        )
        .is_ok());
        for path in [
            r"C:\Users\Public\clashT\clasht-service.exe",
            r"C:\Program Files\clashT\renamed.exe",
            r"C:\Program Files\clashT\subdir\clasht-service.exe",
        ] {
            assert_eq!(
                validate_install_layout(Path::new(path), Path::new(r"C:\Program Files")),
                Err(InstallerError::UnsafeInstallPath)
            );
        }
    }

    #[test]
    fn verifies_size_and_sha256_before_touching_scm() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("asset.exe");
        fs::write(&path, b"fixed asset").unwrap();
        verify_asset(
            &path,
            11,
            "ebd198f127577ce5d88578c446e41cf5bd27d6e3d0168a7c9afae03d23ded6b7",
        )
        .unwrap();
        assert_eq!(
            verify_asset(&path, 10, &"0".repeat(64)),
            Err(InstallerError::AssetSizeMismatch)
        );
        assert_eq!(
            verify_asset(&path, 11, &"0".repeat(64)),
            Err(InstallerError::AssetHashMismatch)
        );
    }

    #[test]
    fn routing_asset_commit_keeps_the_previous_complete_file() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("source.dat");
        let destination = directory.path().join("GeoSite.dat");
        fs::write(&source, b"new fixed routing asset").unwrap();
        fs::write(&destination, b"previous routing asset").unwrap();
        let expected = format!("{:x}", Sha256::digest(b"new fixed routing asset"));

        provision_verified_asset(
            &source,
            &destination,
            b"new fixed routing asset".len() as u64,
            &expected,
        )
        .unwrap();

        assert_eq!(fs::read(&destination).unwrap(), b"new fixed routing asset");
        assert_eq!(
            fs::read(destination.with_extension("previous")).unwrap(),
            b"previous routing asset"
        );
    }

    #[test]
    fn removes_a_new_service_when_configuration_fails() {
        let mut backend = FakeBackend {
            fail_configure: true,
            ..FakeBackend::default()
        };
        assert!(install_transaction(&mut backend).is_err());
        assert_eq!(
            backend.actions,
            vec![
                InstallAction::CreateService,
                InstallAction::ConfigureService,
                InstallAction::RemoveService,
            ]
        );
    }

    #[test]
    fn a_failed_upgrade_keeps_the_previous_service_version() {
        let mut backend = FakeRepairBackend {
            actions: Vec::new(),
            active_version: "old",
            fail_commit: true,
            fail_provision: false,
        };
        assert!(repair_transaction(&mut backend).is_err());
        assert_eq!(
            backend.actions,
            [
                "prepare_security",
                "provision_service_data",
                "commit_version",
                "rollback_service_data"
            ]
        );
        assert_eq!(backend.active_version, "old");
    }

    #[test]
    fn provisioning_failure_removes_only_a_new_service_and_never_commits_an_upgrade() {
        let mut install = FakeBackend {
            fail_provision: true,
            ..FakeBackend::default()
        };
        assert_eq!(
            install_transaction(&mut install),
            Err(InstallerError::Provisioning)
        );
        assert_eq!(
            install.actions,
            [
                InstallAction::CreateService,
                InstallAction::ConfigureService,
                InstallAction::ProvisionServiceData,
                InstallAction::RemoveService,
            ]
        );

        let mut repair = FakeRepairBackend {
            actions: Vec::new(),
            active_version: "old",
            fail_commit: false,
            fail_provision: true,
        };
        assert_eq!(
            repair_transaction(&mut repair),
            Err(InstallerError::Provisioning)
        );
        assert_eq!(
            repair.actions,
            ["prepare_security", "provision_service_data"]
        );
        assert_eq!(repair.active_version, "old");
    }

    #[cfg(windows)]
    #[test]
    fn bare_installer_commands_fail_before_touching_scm() {
        assert_eq!(
            super::install_current(),
            Err(InstallerError::MissingRegisteredUserSid)
        );
        assert_eq!(
            super::repair_current(),
            Err(InstallerError::MissingRegisteredUserSid)
        );
    }

    #[cfg(windows)]
    #[test]
    fn scm_contract_is_local_system_demand_start_with_a_fixed_command() {
        use std::path::PathBuf;
        use windows_service::service::{ServiceStartType, ServiceType};

        let info =
            super::service_info(PathBuf::from(r"C:\Program Files\clashT\clasht-service.exe"));
        assert_eq!(info.name, super::SERVICE_NAME);
        assert_eq!(info.display_name, super::SERVICE_DISPLAY_NAME);
        assert_eq!(info.service_type, ServiceType::OWN_PROCESS);
        assert_eq!(info.start_type, ServiceStartType::OnDemand);
        assert!(info.account_name.is_none());
        assert_eq!(info.launch_arguments, ["service"]);
    }
}
