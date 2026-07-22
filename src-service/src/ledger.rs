use std::{
    collections::BTreeSet,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;
use uuid::Uuid;

use crate::network::{validate_inventory, NetworkInventoryError, NetworkObjectId};

const LEDGER_SCHEMA_VERSION: u16 = 1;
const MAX_LEDGER_BYTES: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LeasePhase {
    Preparing,
    Active,
    Cleaning,
    RecoveryRequired,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NetworkLease {
    pub lease_id: Uuid,
    pub core_pid: u32,
    pub phase: LeasePhase,
    pub recovery_attempts: u8,
    pub managed_objects: BTreeSet<NetworkObjectId>,
}

#[derive(Debug, Eq, Error, PartialEq)]
pub enum LedgerError {
    #[error("network lease ledger is corrupt or unsupported")]
    Corrupt,
    #[error("network lease ledger path is unsafe")]
    UnsafePath,
    #[error("network lease ledger operation failed")]
    Storage,
    #[error("network lease id does not match the active ledger")]
    LeaseMismatch,
}

impl From<NetworkInventoryError> for LedgerError {
    fn from(_: NetworkInventoryError) -> Self {
        Self::Corrupt
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct LedgerPayload {
    schema_version: u16,
    lease_id: Uuid,
    core_pid: u32,
    phase: LeasePhase,
    recovery_attempts: u8,
    managed_objects: BTreeSet<NetworkObjectId>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct StoredLedger {
    #[serde(flatten)]
    payload: LedgerPayload,
    checksum_sha256: String,
}

pub struct LeaseLedger {
    path: PathBuf,
}

impl LeaseLedger {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn load(&self) -> Result<Option<NetworkLease>, LedgerError> {
        let Some(bytes) = read_bounded_regular_file(&self.path)? else {
            return Ok(None);
        };
        let stored: StoredLedger =
            serde_json::from_slice(&bytes).map_err(|_| LedgerError::Corrupt)?;
        if stored.payload.schema_version != LEDGER_SCHEMA_VERSION
            || stored.checksum_sha256 != payload_checksum(&stored.payload)?
        {
            return Err(LedgerError::Corrupt);
        }
        validate_inventory(&stored.payload.managed_objects)?;
        if stored.payload.core_pid == 0 {
            return Err(LedgerError::Corrupt);
        }
        Ok(Some(NetworkLease {
            lease_id: stored.payload.lease_id,
            core_pid: stored.payload.core_pid,
            phase: stored.payload.phase,
            recovery_attempts: stored.payload.recovery_attempts,
            managed_objects: stored.payload.managed_objects,
        }))
    }

    pub fn store(&self, lease: &NetworkLease) -> Result<(), LedgerError> {
        validate_inventory(&lease.managed_objects)?;
        if lease.core_pid == 0 {
            return Err(LedgerError::Corrupt);
        }
        ensure_safe_destination(&self.path)?;
        let payload = LedgerPayload {
            schema_version: LEDGER_SCHEMA_VERSION,
            lease_id: lease.lease_id,
            core_pid: lease.core_pid,
            phase: lease.phase,
            recovery_attempts: lease.recovery_attempts,
            managed_objects: lease.managed_objects.clone(),
        };
        let stored = StoredLedger {
            checksum_sha256: payload_checksum(&payload)?,
            payload,
        };
        let bytes = serde_json::to_vec_pretty(&stored).map_err(|_| LedgerError::Corrupt)?;
        if bytes.len() > MAX_LEDGER_BYTES {
            return Err(LedgerError::Corrupt);
        }
        write_atomic(&self.path, &bytes)
    }

    pub fn clear(&self, expected_lease_id: Uuid) -> Result<(), LedgerError> {
        let Some(active) = self.load()? else {
            return Ok(());
        };
        if active.lease_id != expected_lease_id {
            return Err(LedgerError::LeaseMismatch);
        }
        fs::remove_file(&self.path).map_err(|_| LedgerError::Storage)?;
        if self.path.exists() {
            Err(LedgerError::Storage)
        } else {
            Ok(())
        }
    }
}

fn payload_checksum(payload: &LedgerPayload) -> Result<String, LedgerError> {
    let bytes = serde_json::to_vec(payload).map_err(|_| LedgerError::Corrupt)?;
    Ok(format!("{:X}", Sha256::digest(bytes)))
}

fn ensure_safe_destination(path: &Path) -> Result<(), LedgerError> {
    let parent = path.parent().ok_or(LedgerError::UnsafePath)?;
    let parent_metadata = fs::symlink_metadata(parent).map_err(|_| LedgerError::Storage)?;
    if !parent_metadata.is_dir() || is_reparse_or_symlink(&parent_metadata) {
        return Err(LedgerError::UnsafePath);
    }
    match fs::symlink_metadata(path) {
        Ok(metadata)
            if metadata.is_file()
                && !is_reparse_or_symlink(&metadata)
                && has_single_link(path, &metadata) =>
        {
            Ok(())
        }
        Ok(_) => Err(LedgerError::UnsafePath),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(LedgerError::Storage),
    }
}

fn read_bounded_regular_file(path: &Path) -> Result<Option<Vec<u8>>, LedgerError> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(LedgerError::Storage),
    };
    if !metadata.is_file()
        || is_reparse_or_symlink(&metadata)
        || !has_single_link(path, &metadata)
        || metadata.len() > MAX_LEDGER_BYTES as u64
    {
        return Err(LedgerError::UnsafePath);
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    File::open(path)
        .and_then(|mut file| file.read_to_end(&mut bytes))
        .map_err(|_| LedgerError::Storage)?;
    if bytes.len() > MAX_LEDGER_BYTES {
        return Err(LedgerError::UnsafePath);
    }
    Ok(Some(bytes))
}

#[cfg(windows)]
fn is_reparse_or_symlink(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0000_0400;
    metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(windows))]
fn is_reparse_or_symlink(metadata: &fs::Metadata) -> bool {
    metadata.file_type().is_symlink()
}

#[cfg(windows)]
fn has_single_link(path: &Path, _metadata: &fs::Metadata) -> bool {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    };
    let Ok(file) = File::open(path) else {
        return false;
    };
    let mut information: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    let success =
        unsafe { GetFileInformationByHandle(file.as_raw_handle() as _, &mut information) };
    success != 0 && information.nNumberOfLinks == 1
}

#[cfg(unix)]
fn has_single_link(_path: &Path, metadata: &fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    metadata.nlink() == 1
}

#[cfg(not(any(windows, unix)))]
fn has_single_link(_path: &Path, _metadata: &fs::Metadata) -> bool {
    false
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), LedgerError> {
    let parent = path.parent().ok_or(LedgerError::UnsafePath)?;
    let temp = parent.join(format!(".network-lease.{}.tmp", Uuid::new_v4()));
    let result = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)
            .map_err(|_| LedgerError::Storage)?;
        file.write_all(bytes).map_err(|_| LedgerError::Storage)?;
        file.sync_all().map_err(|_| LedgerError::Storage)?;
        drop(file);
        atomic_replace(&temp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

#[cfg(windows)]
fn atomic_replace(source: &Path, destination: &Path) -> Result<(), LedgerError> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
    };
    let source: Vec<u16> = source.as_os_str().encode_wide().chain(Some(0)).collect();
    let destination: Vec<u16> = destination
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect();
    if unsafe {
        MoveFileExW(
            source.as_ptr(),
            destination.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    } == 0
    {
        Err(LedgerError::Storage)
    } else {
        Ok(())
    }
}

#[cfg(not(windows))]
fn atomic_replace(source: &Path, destination: &Path) -> Result<(), LedgerError> {
    fs::rename(source, destination).map_err(|_| LedgerError::Storage)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::network::NetworkObjectId;

    fn lease() -> NetworkLease {
        NetworkLease {
            lease_id: Uuid::new_v4(),
            core_pid: 42,
            phase: LeasePhase::Active,
            recovery_attempts: 0,
            managed_objects: BTreeSet::from([NetworkObjectId::DnsServer {
                interface_luid: 7,
                server: "1.1.1.1".parse().unwrap(),
            }]),
        }
    }

    #[test]
    fn round_trip_replace_and_repeated_clear_are_safe() {
        let root = tempfile::tempdir().unwrap();
        let ledger = LeaseLedger::new(root.path().join("network-lease.json"));
        let mut expected = lease();
        ledger.store(&expected).unwrap();
        assert_eq!(ledger.load().unwrap(), Some(expected.clone()));

        expected.recovery_attempts = 1;
        expected.phase = LeasePhase::Cleaning;
        ledger.store(&expected).unwrap();
        assert_eq!(ledger.load().unwrap(), Some(expected.clone()));
        ledger.clear(expected.lease_id).unwrap();
        ledger.clear(expected.lease_id).unwrap();
        assert_eq!(ledger.load().unwrap(), None);
    }

    #[test]
    fn corruption_unknown_fields_and_wrong_lease_are_rejected() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("network-lease.json");
        let ledger = LeaseLedger::new(path.clone());
        let expected = lease();
        ledger.store(&expected).unwrap();
        let mut bytes = fs::read(&path).unwrap();
        let index = bytes.iter().position(|byte| *byte == b'4').unwrap();
        bytes[index] = b'5';
        fs::write(&path, bytes).unwrap();
        assert_eq!(ledger.load(), Err(LedgerError::Corrupt));

        fs::write(&path, br#"{"schema_version":1,"unknown":true}"#).unwrap();
        assert_eq!(ledger.load(), Err(LedgerError::Corrupt));

        ledger.store(&expected).unwrap();
        assert_eq!(
            ledger.clear(Uuid::new_v4()),
            Err(LedgerError::LeaseMismatch)
        );
        assert_eq!(ledger.load().unwrap(), Some(expected));
    }

    #[test]
    fn directories_and_oversized_ledgers_fail_closed() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("network-lease.json");
        fs::create_dir(&path).unwrap();
        let ledger = LeaseLedger::new(path.clone());
        assert_eq!(ledger.load(), Err(LedgerError::UnsafePath));

        fs::remove_dir(&path).unwrap();
        fs::write(&path, vec![b'x'; MAX_LEDGER_BYTES + 1]).unwrap();
        assert_eq!(ledger.load(), Err(LedgerError::UnsafePath));
    }

    #[test]
    fn hardlinked_ledger_is_rejected_without_modifying_either_name() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("network-lease.json");
        let alias = root.path().join("ledger-alias.json");
        let ledger = LeaseLedger::new(path.clone());
        ledger.store(&lease()).unwrap();
        fs::hard_link(&path, &alias).unwrap();

        assert_eq!(ledger.load(), Err(LedgerError::UnsafePath));
        assert!(path.exists());
        assert!(alias.exists());
    }
}
