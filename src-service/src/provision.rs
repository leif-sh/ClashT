use std::path::{Path, PathBuf};

use clasht_tun_protocol::MAC_BYTES;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::security::{service_data_sddl, SecurityError};

const DATA_DIRECTORY_NAME: &str = "clashT";
const IDENTITY_FILE_NAME: &str = "service.json";
const SECRET_FILE_NAME: &str = "service.secret";
const IDENTITY_SCHEMA_VERSION: u16 = 1;
const SERVICE_NAME: &str = "clashTService";
const MAX_IDENTITY_BYTES: usize = 4 * 1024;

#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct ServiceIdentity {
    schema_version: u16,
    service_name: String,
    registered_user_sid: String,
}

#[derive(Debug, Eq, Error, PartialEq)]
pub enum ProvisionError {
    #[error(transparent)]
    Security(#[from] SecurityError),
    #[error("service data path is not a regular managed object")]
    UnsafePath,
    #[error("service data is bound to a different registered user")]
    IdentityMismatch,
    #[error("service IPC secret is invalid")]
    InvalidSecret,
    #[error("service data operation failed")]
    Storage,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ServiceDataPaths {
    pub root: PathBuf,
    pub runtime: PathBuf,
    pub state: PathBuf,
    pub logs: PathBuf,
    pub identity: PathBuf,
    pub secret: PathBuf,
}

pub struct ProvisionReceipt {
    paths: ServiceDataPaths,
    created_files: Vec<PathBuf>,
    created_directories: Vec<PathBuf>,
}

impl ProvisionReceipt {
    pub fn commit(self) -> ServiceDataPaths {
        self.paths
    }

    #[cfg(windows)]
    pub fn rollback(self) -> Result<(), ProvisionError> {
        let mut storage = WindowsProvisionStorage;
        for path in self.created_files.iter().rev() {
            storage.remove_file(path);
        }
        for path in self.created_directories.iter().rev() {
            storage.remove_directory(path);
        }
        for path in self
            .created_files
            .iter()
            .chain(self.created_directories.iter())
        {
            if storage.path_kind(path)?.is_some() {
                return Err(ProvisionError::Storage);
            }
        }
        Ok(())
    }
}

impl ServiceDataPaths {
    pub fn from_program_data(program_data: &Path) -> Result<Self, ProvisionError> {
        if !program_data.is_absolute() {
            return Err(ProvisionError::UnsafePath);
        }
        let root = program_data.join(DATA_DIRECTORY_NAME);
        Ok(Self {
            runtime: root.join("runtime"),
            state: root.join("state"),
            logs: root.join("logs"),
            identity: root.join(IDENTITY_FILE_NAME),
            secret: root.join(SECRET_FILE_NAME),
            root,
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PathKind {
    Directory,
    File,
    ReparsePoint,
}

trait ProvisionStorage {
    fn path_kind(&self, path: &Path) -> Result<Option<PathKind>, ProvisionError>;
    fn create_directory(&mut self, path: &Path, sddl: &str) -> Result<(), ProvisionError>;
    fn create_file(&mut self, path: &Path, bytes: &[u8], sddl: &str) -> Result<(), ProvisionError>;
    fn read_file(&self, path: &Path) -> Result<Vec<u8>, ProvisionError>;
    fn file_link_count(&self, path: &Path) -> Result<u64, ProvisionError>;
    fn apply_acl(&mut self, path: &Path, sddl: &str) -> Result<(), ProvisionError>;
    fn remove_file(&mut self, path: &Path);
    fn remove_directory(&mut self, path: &Path);
}

#[cfg(windows)]
pub fn provision_current_machine(
    registered_user_sid: &str,
    service_sid: &str,
) -> Result<ProvisionReceipt, ProvisionError> {
    let paths = ServiceDataPaths::from_program_data(&program_data_path()?)?;
    let mut storage = WindowsProvisionStorage;
    provision_with_storage(&mut storage, paths, registered_user_sid, service_sid)
}

#[cfg(windows)]
pub fn program_data_path() -> Result<PathBuf, ProvisionError> {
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
        return Err(ProvisionError::Storage);
    }
    let mut length = 0;
    while unsafe { *raw.add(length) } != 0 {
        length += 1;
    }
    let path = PathBuf::from(String::from_utf16_lossy(unsafe {
        std::slice::from_raw_parts(raw, length)
    }));
    unsafe {
        CoTaskMemFree(raw.cast());
    }
    if !path.is_absolute() {
        return Err(ProvisionError::UnsafePath);
    }
    ensure_persistent_acl_volume(&path)?;
    Ok(path)
}

#[cfg(windows)]
fn ensure_persistent_acl_volume(path: &Path) -> Result<(), ProvisionError> {
    use windows_sys::Win32::{
        Storage::FileSystem::{GetVolumeInformationW, GetVolumePathNameW},
        System::SystemServices::FILE_PERSISTENT_ACLS,
    };
    let path_text = path.to_string_lossy();
    if path_text.starts_with(r"\\") {
        return Err(ProvisionError::UnsafePath);
    }
    let path = wide(path);
    let mut volume = vec![0_u16; 32_768];
    if unsafe { GetVolumePathNameW(path.as_ptr(), volume.as_mut_ptr(), volume.len() as u32) } == 0 {
        return Err(ProvisionError::Storage);
    }
    let mut flags = 0;
    if unsafe {
        GetVolumeInformationW(
            volume.as_ptr(),
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut flags,
            std::ptr::null_mut(),
            0,
        )
    } == 0
    {
        return Err(ProvisionError::Storage);
    }
    if flags & FILE_PERSISTENT_ACLS == 0 {
        Err(ProvisionError::UnsafePath)
    } else {
        Ok(())
    }
}

fn provision_with_storage(
    storage: &mut impl ProvisionStorage,
    paths: ServiceDataPaths,
    registered_user_sid: &str,
    service_sid: &str,
) -> Result<ProvisionReceipt, ProvisionError> {
    let policy = service_data_sddl(registered_user_sid, service_sid)?;
    preflight_existing(storage, &paths, registered_user_sid)?;
    let mut created_files = Vec::new();
    let mut created_directories = Vec::new();
    let result = (|| {
        ensure_directory(
            storage,
            &paths.root,
            &policy.root_directory,
            &mut created_directories,
        )?;
        for path in [&paths.runtime, &paths.state, &paths.logs] {
            ensure_directory(
                storage,
                path,
                &policy.private_directory,
                &mut created_directories,
            )?;
        }

        let identity = serde_json::to_vec_pretty(&ServiceIdentity {
            schema_version: IDENTITY_SCHEMA_VERSION,
            service_name: SERVICE_NAME.into(),
            registered_user_sid: registered_user_sid.into(),
        })
        .map_err(|_| ProvisionError::Storage)?;
        ensure_file(
            storage,
            &paths.identity,
            &identity,
            &policy.identity_file,
            &mut created_files,
            |_| true,
            ProvisionError::IdentityMismatch,
        )?;

        let mut secret = [0_u8; MAC_BYTES];
        getrandom::fill(&mut secret).map_err(|_| ProvisionError::Storage)?;
        ensure_file(
            storage,
            &paths.secret,
            &secret,
            &policy.secret_file,
            &mut created_files,
            |bytes| bytes.len() == MAC_BYTES,
            ProvisionError::InvalidSecret,
        )?;
        Ok(ProvisionReceipt {
            paths: paths.clone(),
            created_files: created_files.clone(),
            created_directories: created_directories.clone(),
        })
    })();

    if result.is_err() {
        for path in created_files.iter().rev() {
            storage.remove_file(path);
        }
        for path in created_directories.iter().rev() {
            storage.remove_directory(path);
        }
    }
    result
}

fn preflight_existing(
    storage: &impl ProvisionStorage,
    paths: &ServiceDataPaths,
    registered_user_sid: &str,
) -> Result<(), ProvisionError> {
    for path in [&paths.root, &paths.runtime, &paths.state, &paths.logs] {
        if matches!(
            storage.path_kind(path)?,
            Some(PathKind::File | PathKind::ReparsePoint)
        ) {
            return Err(ProvisionError::UnsafePath);
        }
    }

    let identity_exists = preflight_file(storage, &paths.identity)?;
    let secret_exists = preflight_file(storage, &paths.secret)?;
    if secret_exists && !identity_exists {
        return Err(ProvisionError::IdentityMismatch);
    }
    if identity_exists {
        let bytes = storage.read_file(&paths.identity)?;
        if bytes.len() > MAX_IDENTITY_BYTES {
            return Err(ProvisionError::IdentityMismatch);
        }
        let identity: ServiceIdentity =
            serde_json::from_slice(&bytes).map_err(|_| ProvisionError::IdentityMismatch)?;
        if identity.schema_version != IDENTITY_SCHEMA_VERSION
            || identity.service_name != SERVICE_NAME
            || identity.registered_user_sid != registered_user_sid
        {
            return Err(ProvisionError::IdentityMismatch);
        }
    }
    if secret_exists && storage.read_file(&paths.secret)?.len() != MAC_BYTES {
        return Err(ProvisionError::InvalidSecret);
    }
    Ok(())
}

fn preflight_file(storage: &impl ProvisionStorage, path: &Path) -> Result<bool, ProvisionError> {
    match storage.path_kind(path)? {
        None => Ok(false),
        Some(PathKind::File) if storage.file_link_count(path)? == 1 => Ok(true),
        Some(PathKind::File | PathKind::Directory | PathKind::ReparsePoint) => {
            Err(ProvisionError::UnsafePath)
        }
    }
}

fn ensure_directory(
    storage: &mut impl ProvisionStorage,
    path: &Path,
    sddl: &str,
    created: &mut Vec<PathBuf>,
) -> Result<(), ProvisionError> {
    match storage.path_kind(path)? {
        None => {
            storage.create_directory(path, sddl)?;
            created.push(path.to_path_buf());
            Ok(())
        }
        Some(PathKind::Directory) => storage.apply_acl(path, sddl),
        Some(PathKind::File | PathKind::ReparsePoint) => Err(ProvisionError::UnsafePath),
    }
}

#[allow(clippy::too_many_arguments)]
fn ensure_file(
    storage: &mut impl ProvisionStorage,
    path: &Path,
    new_bytes: &[u8],
    sddl: &str,
    created: &mut Vec<PathBuf>,
    validate: impl FnOnce(&[u8]) -> bool,
    invalid_error: ProvisionError,
) -> Result<(), ProvisionError> {
    match storage.path_kind(path)? {
        None => {
            storage.create_file(path, new_bytes, sddl)?;
            created.push(path.to_path_buf());
            Ok(())
        }
        Some(PathKind::File) => {
            let bytes = storage.read_file(path)?;
            if !validate(&bytes) {
                return Err(invalid_error);
            }
            storage.apply_acl(path, sddl)
        }
        Some(PathKind::Directory | PathKind::ReparsePoint) => Err(ProvisionError::UnsafePath),
    }
}

#[cfg(windows)]
struct WindowsProvisionStorage;

#[cfg(windows)]
impl ProvisionStorage for WindowsProvisionStorage {
    fn path_kind(&self, path: &Path) -> Result<Option<PathKind>, ProvisionError> {
        use windows_sys::Win32::{
            Foundation::{GetLastError, ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND},
            Storage::FileSystem::{
                GetFileAttributesW, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
                INVALID_FILE_ATTRIBUTES,
            },
        };
        let path = wide(path);
        let attributes = unsafe { GetFileAttributesW(path.as_ptr()) };
        if attributes == INVALID_FILE_ATTRIBUTES {
            return match unsafe { GetLastError() } {
                ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(None),
                _ => Err(ProvisionError::Storage),
            };
        }
        if attributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            Ok(Some(PathKind::ReparsePoint))
        } else if attributes & FILE_ATTRIBUTE_DIRECTORY != 0 {
            Ok(Some(PathKind::Directory))
        } else {
            Ok(Some(PathKind::File))
        }
    }

    fn create_directory(&mut self, path: &Path, sddl: &str) -> Result<(), ProvisionError> {
        use windows_sys::Win32::Storage::FileSystem::CreateDirectoryW;
        let descriptor = SecurityDescriptor::from_sddl(sddl)?;
        let attributes = descriptor.attributes();
        let path = wide(path);
        if unsafe { CreateDirectoryW(path.as_ptr(), &attributes) } == 0 {
            return Err(ProvisionError::Storage);
        }
        Ok(())
    }

    fn create_file(&mut self, path: &Path, bytes: &[u8], sddl: &str) -> Result<(), ProvisionError> {
        use std::{fs::File, io::Write, os::windows::io::FromRawHandle};
        use windows_sys::Win32::{
            Foundation::{GENERIC_WRITE, INVALID_HANDLE_VALUE},
            Storage::FileSystem::{CreateFileW, CREATE_NEW, FILE_ATTRIBUTE_NORMAL},
        };
        let descriptor = SecurityDescriptor::from_sddl(sddl)?;
        let attributes = descriptor.attributes();
        let path_wide = wide(path);
        let handle = unsafe {
            CreateFileW(
                path_wide.as_ptr(),
                GENERIC_WRITE,
                0,
                &attributes,
                CREATE_NEW,
                FILE_ATTRIBUTE_NORMAL,
                std::ptr::null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return Err(ProvisionError::Storage);
        }
        let mut file = unsafe { File::from_raw_handle(handle) };
        if file.write_all(bytes).is_err() || file.sync_all().is_err() {
            drop(file);
            let _ = std::fs::remove_file(path);
            return Err(ProvisionError::Storage);
        }
        Ok(())
    }

    fn read_file(&self, path: &Path) -> Result<Vec<u8>, ProvisionError> {
        std::fs::read(path).map_err(|_| ProvisionError::Storage)
    }

    fn file_link_count(&self, path: &Path) -> Result<u64, ProvisionError> {
        let handle = open_no_follow(
            path,
            windows_sys::Win32::Storage::FileSystem::FILE_READ_ATTRIBUTES,
        )?;
        let information = handle_information(&handle)?;
        Ok(information.nNumberOfLinks as u64)
    }

    fn apply_acl(&mut self, path: &Path, sddl: &str) -> Result<(), ProvisionError> {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::{
            Security::{
                Authorization, GetSecurityDescriptorDacl, ACL, DACL_SECURITY_INFORMATION,
                PROTECTED_DACL_SECURITY_INFORMATION,
            },
            Storage::FileSystem::{READ_CONTROL, WRITE_DAC},
        };
        let descriptor = SecurityDescriptor::from_sddl(sddl)?;
        let handle = open_no_follow(path, READ_CONTROL | WRITE_DAC)?;
        let information = handle_information(&handle)?;
        if information.dwFileAttributes
            & windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT
            != 0
        {
            return Err(ProvisionError::UnsafePath);
        }
        let mut present = 0;
        let mut defaulted = 0;
        let mut dacl: *mut ACL = std::ptr::null_mut();
        if unsafe {
            GetSecurityDescriptorDacl(descriptor.0, &mut present, &mut dacl, &mut defaulted)
        } == 0
            || present == 0
            || dacl.is_null()
        {
            return Err(ProvisionError::Storage);
        }
        let result = unsafe {
            Authorization::SetSecurityInfo(
                handle.as_raw_handle() as _,
                Authorization::SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                dacl,
                std::ptr::null_mut(),
            )
        };
        if result != 0 {
            Err(ProvisionError::Storage)
        } else {
            Ok(())
        }
    }

    fn remove_file(&mut self, path: &Path) {
        let _ = std::fs::remove_file(path);
    }

    fn remove_directory(&mut self, path: &Path) {
        let _ = std::fs::remove_dir(path);
    }
}

#[cfg(windows)]
struct SecurityDescriptor(*mut std::ffi::c_void);

#[cfg(windows)]
impl SecurityDescriptor {
    fn from_sddl(sddl: &str) -> Result<Self, ProvisionError> {
        use windows_sys::Win32::Security::Authorization;
        let sddl: Vec<u16> = sddl.encode_utf16().chain(Some(0)).collect();
        let mut descriptor = std::ptr::null_mut();
        let result = unsafe {
            Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl.as_ptr(),
                Authorization::SDDL_REVISION_1,
                &mut descriptor,
                std::ptr::null_mut(),
            )
        };
        if result == 0 {
            Err(ProvisionError::Storage)
        } else {
            Ok(Self(descriptor))
        }
    }

    fn attributes(&self) -> windows_sys::Win32::Security::SECURITY_ATTRIBUTES {
        windows_sys::Win32::Security::SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<windows_sys::Win32::Security::SECURITY_ATTRIBUTES>()
                as u32,
            lpSecurityDescriptor: self.0,
            bInheritHandle: 0,
        }
    }
}

#[cfg(windows)]
impl Drop for SecurityDescriptor {
    fn drop(&mut self) {
        unsafe {
            windows_sys::Win32::Foundation::LocalFree(self.0);
        }
    }
}

#[cfg(windows)]
fn wide(path: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    path.as_os_str().encode_wide().chain(Some(0)).collect()
}

#[cfg(windows)]
fn open_no_follow(
    path: &Path,
    access: u32,
) -> Result<std::os::windows::io::OwnedHandle, ProvisionError> {
    use std::os::windows::io::{FromRawHandle, OwnedHandle, RawHandle};
    use windows_sys::Win32::{
        Foundation::INVALID_HANDLE_VALUE,
        Storage::FileSystem::{
            CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
            FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
        },
    };
    let path = wide(path);
    let handle = unsafe {
        CreateFileW(
            path.as_ptr(),
            access,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
            std::ptr::null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        Err(ProvisionError::Storage)
    } else {
        Ok(unsafe { OwnedHandle::from_raw_handle(handle as RawHandle) })
    }
}

#[cfg(windows)]
fn handle_information(
    handle: &std::os::windows::io::OwnedHandle,
) -> Result<windows_sys::Win32::Storage::FileSystem::BY_HANDLE_FILE_INFORMATION, ProvisionError> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    };
    let mut information: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    if unsafe { GetFileInformationByHandle(handle.as_raw_handle() as _, &mut information) } == 0 {
        Err(ProvisionError::Storage)
    } else {
        Ok(information)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};

    use super::*;

    #[derive(Default)]
    struct FakeStorage {
        objects: HashMap<PathBuf, (PathKind, Vec<u8>)>,
        acls: HashMap<PathBuf, String>,
        fail_operation: Option<usize>,
        operations: usize,
        removed: HashSet<PathBuf>,
        hard_links: HashMap<PathBuf, u64>,
    }

    impl FakeStorage {
        fn step(&mut self) -> Result<(), ProvisionError> {
            self.operations += 1;
            if self.fail_operation == Some(self.operations) {
                Err(ProvisionError::Storage)
            } else {
                Ok(())
            }
        }
    }

    impl ProvisionStorage for FakeStorage {
        fn path_kind(&self, path: &Path) -> Result<Option<PathKind>, ProvisionError> {
            Ok(self.objects.get(path).map(|(kind, _)| *kind))
        }

        fn create_directory(&mut self, path: &Path, sddl: &str) -> Result<(), ProvisionError> {
            self.step()?;
            self.objects
                .insert(path.to_path_buf(), (PathKind::Directory, Vec::new()));
            self.acls.insert(path.to_path_buf(), sddl.into());
            Ok(())
        }

        fn create_file(
            &mut self,
            path: &Path,
            bytes: &[u8],
            sddl: &str,
        ) -> Result<(), ProvisionError> {
            self.step()?;
            self.objects
                .insert(path.to_path_buf(), (PathKind::File, bytes.to_vec()));
            self.acls.insert(path.to_path_buf(), sddl.into());
            Ok(())
        }

        fn read_file(&self, path: &Path) -> Result<Vec<u8>, ProvisionError> {
            self.objects
                .get(path)
                .map(|(_, bytes)| bytes.clone())
                .ok_or(ProvisionError::Storage)
        }

        fn file_link_count(&self, path: &Path) -> Result<u64, ProvisionError> {
            Ok(self.hard_links.get(path).copied().unwrap_or(1))
        }

        fn apply_acl(&mut self, path: &Path, sddl: &str) -> Result<(), ProvisionError> {
            self.step()?;
            self.acls.insert(path.to_path_buf(), sddl.into());
            Ok(())
        }

        fn remove_file(&mut self, path: &Path) {
            self.objects.remove(path);
            self.removed.insert(path.to_path_buf());
        }

        fn remove_directory(&mut self, path: &Path) {
            if !self
                .objects
                .keys()
                .any(|candidate| candidate.parent() == Some(path))
            {
                self.objects.remove(path);
                self.removed.insert(path.to_path_buf());
            }
        }
    }

    fn paths() -> ServiceDataPaths {
        ServiceDataPaths::from_program_data(Path::new(r"C:\ProgramData")).unwrap()
    }

    fn provision(storage: &mut FakeStorage) -> Result<ServiceDataPaths, ProvisionError> {
        provision_with_storage(
            storage,
            paths(),
            "S-1-5-21-100-200-300-1001",
            "S-1-5-80-1-2-3-4-5",
        )
        .map(ProvisionReceipt::commit)
    }

    #[test]
    fn first_provision_creates_fixed_layout_and_repair_preserves_secret() {
        let mut storage = FakeStorage::default();
        let paths = provision(&mut storage).unwrap();
        let first_secret = storage.objects[&paths.secret].1.clone();
        assert_eq!(first_secret.len(), MAC_BYTES);
        let identity: ServiceIdentity =
            serde_json::from_slice(&storage.objects[&paths.identity].1).unwrap();
        assert_eq!(identity.schema_version, IDENTITY_SCHEMA_VERSION);
        assert_eq!(identity.service_name, SERVICE_NAME);
        assert_eq!(identity.registered_user_sid, "S-1-5-21-100-200-300-1001");

        provision(&mut storage).unwrap();
        assert_eq!(storage.objects[&paths.secret].1, first_secret);
        assert!(storage.acls[&paths.secret].contains("(A;;GR;;;S-1-5-21"));
    }

    #[test]
    fn repair_refuses_identity_changes_and_invalid_secrets() {
        let mut storage = FakeStorage::default();
        let paths = provision(&mut storage).unwrap();
        storage.objects.get_mut(&paths.identity).unwrap().1 = br#"{"schema_version":1,"service_name":"clashTService","registered_user_sid":"S-1-5-21-9-9-9-9"}"#.to_vec();
        assert_eq!(
            provision(&mut storage),
            Err(ProvisionError::IdentityMismatch)
        );

        storage.objects.get_mut(&paths.identity).unwrap().1 =
            serde_json::to_vec(&ServiceIdentity {
                schema_version: IDENTITY_SCHEMA_VERSION,
                service_name: SERVICE_NAME.into(),
                registered_user_sid: "S-1-5-21-100-200-300-1001".into(),
            })
            .unwrap();
        storage
            .objects
            .get_mut(&paths.secret)
            .unwrap()
            .1
            .truncate(31);
        assert_eq!(provision(&mut storage), Err(ProvisionError::InvalidSecret));
    }

    #[test]
    fn identity_schema_is_bounded_and_rejects_unknown_fields() {
        let mut storage = FakeStorage::default();
        let paths = provision(&mut storage).unwrap();
        storage.objects.get_mut(&paths.identity).unwrap().1 = br#"{
            "schema_version": 1,
            "service_name": "clashTService",
            "registered_user_sid": "S-1-5-21-100-200-300-1001",
            "secret": "must-not-be-accepted"
        }"#
        .to_vec();
        assert_eq!(
            provision(&mut storage),
            Err(ProvisionError::IdentityMismatch)
        );

        storage.objects.get_mut(&paths.identity).unwrap().1 = vec![b' '; MAX_IDENTITY_BYTES + 1];
        assert_eq!(
            provision(&mut storage),
            Err(ProvisionError::IdentityMismatch)
        );
    }

    #[test]
    fn reparse_points_fail_closed_before_files_are_created() {
        let mut storage = FakeStorage::default();
        let paths = paths();
        storage
            .objects
            .insert(paths.root.clone(), (PathKind::ReparsePoint, Vec::new()));
        assert_eq!(provision(&mut storage), Err(ProvisionError::UnsafePath));
        assert!(!storage.objects.contains_key(&paths.secret));
    }

    #[test]
    fn secret_without_identity_and_hardlinked_files_are_rejected() {
        let mut storage = FakeStorage::default();
        let paths = paths();
        storage.objects.insert(
            paths.secret.clone(),
            (PathKind::File, vec![0x41; MAC_BYTES]),
        );
        assert_eq!(
            provision(&mut storage),
            Err(ProvisionError::IdentityMismatch)
        );

        storage.objects.remove(&paths.secret);
        provision(&mut storage).unwrap();
        storage.hard_links.insert(paths.secret.clone(), 2);
        assert_eq!(provision(&mut storage), Err(ProvisionError::UnsafePath));
    }

    #[test]
    fn identity_only_interruption_can_create_a_new_secret() {
        let mut storage = FakeStorage::default();
        let paths = provision(&mut storage).unwrap();
        storage.objects.remove(&paths.secret);
        let repaired = provision(&mut storage).unwrap();
        assert_eq!(repaired, paths);
        assert_eq!(storage.objects[&paths.secret].1.len(), MAC_BYTES);
    }

    #[test]
    fn failures_remove_only_objects_created_by_the_current_attempt() {
        for failure in 1..=6 {
            let mut storage = FakeStorage {
                fail_operation: Some(failure),
                ..FakeStorage::default()
            };
            let paths = paths();
            assert!(provision(&mut storage).is_err(), "operation {failure}");
            for path in [
                paths.secret,
                paths.identity,
                paths.logs,
                paths.state,
                paths.runtime,
                paths.root,
            ] {
                assert!(
                    !storage.objects.contains_key(&path),
                    "operation {failure}: {path:?}"
                );
            }
        }
    }

    #[test]
    fn failed_repair_never_removes_preexisting_objects() {
        let mut storage = FakeStorage::default();
        let paths = provision(&mut storage).unwrap();
        let original = storage.objects.clone();
        storage.removed.clear();
        storage.operations = 0;
        storage.fail_operation = Some(1);

        assert_eq!(provision(&mut storage), Err(ProvisionError::Storage));
        assert_eq!(storage.objects, original);
        assert!(storage.removed.is_empty());
        assert!(storage.objects.contains_key(&paths.secret));
    }

    #[test]
    fn relative_program_data_paths_are_rejected() {
        assert_eq!(
            ServiceDataPaths::from_program_data(Path::new("ProgramData")),
            Err(ProvisionError::UnsafePath)
        );
    }

    #[cfg(windows)]
    #[test]
    fn program_data_comes_from_the_windows_known_folder() {
        let path = super::program_data_path().unwrap();
        assert!(path.is_absolute());
        assert_ne!(
            path,
            PathBuf::from(std::env::var_os("TEMP").unwrap_or_default())
        );
    }
}
