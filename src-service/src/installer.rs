use std::{fs::File, io::Read, path::Path};

use sha2::{Digest, Sha256};
use thiserror::Error;

pub const SERVICE_NAME: &str = "clashTService";
pub const SERVICE_DISPLAY_NAME: &str = "clashT Experimental TUN Service";
const INSTALL_DIRECTORY_NAME: &str = "clashT";
const SERVICE_FILE_NAME: &str = "clasht-service.exe";
const MIHOMO_FILE_NAME: &str = "mihomo.exe";
const MIHOMO_SIZE: u64 = 47_169_024;
const MIHOMO_SHA256: &str = "77F8DEE03001916C2B7C28C3094690BC5F78F0E8C2187F1488073214417DC44D";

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
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InstallAction {
    CreateService,
    ConfigureService,
    RemoveService,
}

pub trait InstallBackend {
    fn create_service(&mut self) -> Result<(), InstallerError>;
    fn configure_service(&mut self) -> Result<(), InstallerError>;
    fn remove_service(&mut self) -> Result<(), InstallerError>;
}

pub trait RepairBackend {
    fn prepare_security(&mut self) -> Result<(), InstallerError>;
    fn commit_version(&mut self) -> Result<(), InstallerError>;
}

pub fn install_transaction(backend: &mut impl InstallBackend) -> Result<(), InstallerError> {
    backend.create_service()?;
    if let Err(error) = backend.configure_service() {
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
    backend.commit_version()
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
    let mut file = File::open(path).map_err(|_| InstallerError::AssetUnavailable)?;
    let metadata = file
        .metadata()
        .map_err(|_| InstallerError::AssetUnavailable)?;
    if metadata.len() != expected_size {
        return Err(InstallerError::AssetSizeMismatch);
    }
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
    let executable = std::env::current_exe().map_err(|_| InstallerError::UnsafeInstallPath)?;
    let program_files = std::env::var_os("ProgramFiles")
        .map(std::path::PathBuf::from)
        .ok_or(InstallerError::UnsafeInstallPath)?;
    validate_install_layout(&executable, &program_files)?;
    let mihomo = executable.with_file_name(MIHOMO_FILE_NAME);
    verify_asset(&mihomo, MIHOMO_SIZE, MIHOMO_SHA256)?;
    let mut backend = WindowsInstallBackend::new(executable)?;
    install_transaction(&mut backend)
}

#[cfg(windows)]
pub fn repair_current() -> Result<(), InstallerError> {
    use windows_service::{
        service::ServiceAccess,
        service_manager::{ServiceManager, ServiceManagerAccess},
    };

    let executable = std::env::current_exe().map_err(|_| InstallerError::UnsafeInstallPath)?;
    let program_files = std::env::var_os("ProgramFiles")
        .map(std::path::PathBuf::from)
        .ok_or(InstallerError::UnsafeInstallPath)?;
    validate_install_layout(&executable, &program_files)?;
    verify_asset(
        &executable.with_file_name(MIHOMO_FILE_NAME),
        MIHOMO_SIZE,
        MIHOMO_SHA256,
    )?;

    let manager = ServiceManager::local_computer(
        None::<&str>,
        ServiceManagerAccess::CONNECT | ServiceManagerAccess::CREATE_SERVICE,
    )
    .map_err(backend_error)?;
    match manager.open_service(
        SERVICE_NAME,
        ServiceAccess::CHANGE_CONFIG | ServiceAccess::QUERY_CONFIG,
    ) {
        Ok(service) => {
            let mut backend = WindowsRepairBackend {
                service,
                info: service_info(executable),
            };
            repair_transaction(&mut backend)
        }
        Err(error) if service_is_missing(&error) => install_current(),
        Err(error) => Err(backend_error(error)),
    }
}

#[cfg(windows)]
pub fn uninstall_current() -> Result<(), InstallerError> {
    use windows_service::{
        service::ServiceAccess,
        service_manager::{ServiceManager, ServiceManagerAccess},
    };

    let manager = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)
        .map_err(backend_error)?;
    match manager.open_service(SERVICE_NAME, ServiceAccess::DELETE) {
        Ok(service) => service.delete().map_err(backend_error),
        Err(error) if service_is_missing(&error) => Ok(()),
        Err(error) => Err(backend_error(error)),
    }
}

#[cfg(windows)]
struct WindowsInstallBackend {
    manager: windows_service::service_manager::ServiceManager,
    info: windows_service::service::ServiceInfo,
    service: Option<windows_service::service::Service>,
}

#[cfg(windows)]
struct WindowsRepairBackend {
    service: windows_service::service::Service,
    info: windows_service::service::ServiceInfo,
}

#[cfg(windows)]
impl RepairBackend for WindowsRepairBackend {
    fn prepare_security(&mut self) -> Result<(), InstallerError> {
        configure_service(&self.service)
    }

    fn commit_version(&mut self) -> Result<(), InstallerError> {
        self.service
            .change_config(&self.info)
            .map_err(backend_error)
    }
}

#[cfg(windows)]
impl WindowsInstallBackend {
    fn new(executable: std::path::PathBuf) -> Result<Self, InstallerError> {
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
        })
    }
}

#[cfg(windows)]
impl InstallBackend for WindowsInstallBackend {
    fn create_service(&mut self) -> Result<(), InstallerError> {
        use windows_service::service::ServiceAccess;
        let access = ServiceAccess::CHANGE_CONFIG | ServiceAccess::DELETE;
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
        )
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
fn configure_service(service: &windows_service::service::Service) -> Result<(), InstallerError> {
    use windows_service::service::ServiceSidType;
    service
        .set_description("Provides the privileged boundary for clashT experimental TUN mode.")
        .map_err(backend_error)?;
    service
        .set_config_service_sid_info(ServiceSidType::Restricted)
        .map_err(backend_error)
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

    use super::{
        install_transaction, repair_transaction, validate_install_layout, verify_asset,
        InstallAction, InstallBackend, InstallerError, RepairBackend,
    };

    #[derive(Default)]
    struct FakeBackend {
        actions: Vec<InstallAction>,
        fail_configure: bool,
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

        fn remove_service(&mut self) -> Result<(), InstallerError> {
            self.actions.push(InstallAction::RemoveService);
            Ok(())
        }
    }

    struct FakeRepairBackend {
        actions: Vec<&'static str>,
        active_version: &'static str,
        fail_commit: bool,
    }

    impl RepairBackend for FakeRepairBackend {
        fn prepare_security(&mut self) -> Result<(), InstallerError> {
            self.actions.push("prepare_security");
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
        };
        assert!(repair_transaction(&mut backend).is_err());
        assert_eq!(backend.actions, ["prepare_security", "commit_version"]);
        assert_eq!(backend.active_version, "old");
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
