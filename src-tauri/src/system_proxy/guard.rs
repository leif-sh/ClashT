use std::{fs, path::PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    error::AppError,
    profile::storage::{atomic_write, backup_corrupt_file},
    system_proxy::WindowsProxySnapshot,
};

const GUARD_VERSION: u16 = 1;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ProxyGuardPhase {
    Prepared,
    Applied,
    Restoring,
    OwnershipLost,
}

#[cfg(test)]
mod tests {
    use std::fs;

    use crate::{error::AppError, system_proxy::WindowsProxySnapshot};

    use super::{ProxyGuard, ProxyGuardRepository};

    #[test]
    fn corrupt_guard_is_backed_up_and_blocks_writes() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("proxy-guard.json");
        fs::write(&path, "not-json").unwrap();

        let mut repository = ProxyGuardRepository::load(path.clone()).unwrap();
        assert!(repository.is_corrupt());
        assert!(path.with_extension("json.corrupt").exists());
        assert!(matches!(
            repository.save(ProxyGuard::prepared(
                WindowsProxySnapshot::default(),
                WindowsProxySnapshot::default(),
            )),
            Err(AppError::SystemProxyGuardCorrupt)
        ));
        assert!(ProxyGuardRepository::load(path).unwrap().is_corrupt());
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct ProxyGuard {
    schema_version: u16,
    pub(crate) id: Uuid,
    pub(crate) phase: ProxyGuardPhase,
    pub(crate) original: WindowsProxySnapshot,
    pub(crate) applied: WindowsProxySnapshot,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

impl ProxyGuard {
    pub(crate) fn prepared(original: WindowsProxySnapshot, applied: WindowsProxySnapshot) -> Self {
        let now = Utc::now();
        Self {
            schema_version: GUARD_VERSION,
            id: Uuid::new_v4(),
            phase: ProxyGuardPhase::Prepared,
            original,
            applied,
            created_at: now,
            updated_at: now,
        }
    }

    pub(crate) fn set_phase(&mut self, phase: ProxyGuardPhase) {
        self.phase = phase;
        self.updated_at = Utc::now();
    }

    pub(crate) fn set_applied(&mut self, applied: WindowsProxySnapshot) {
        self.applied = applied;
        self.updated_at = Utc::now();
    }

    fn valid(&self) -> bool {
        self.schema_version == GUARD_VERSION
    }
}

#[derive(Debug)]
pub(crate) struct ProxyGuardRepository {
    path: PathBuf,
    guard: Option<ProxyGuard>,
    corrupt: bool,
}

impl ProxyGuardRepository {
    pub(crate) fn load(path: PathBuf) -> Result<Self, AppError> {
        match fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice::<ProxyGuard>(&bytes) {
                Ok(guard) if guard.valid() => Ok(Self {
                    path,
                    guard: Some(guard),
                    corrupt: false,
                }),
                _ => {
                    backup_corrupt_file(&path)?;
                    Ok(Self {
                        path,
                        guard: None,
                        corrupt: true,
                    })
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let corrupt = path.with_extension("json.corrupt").exists();
                Ok(Self {
                    path,
                    guard: None,
                    corrupt,
                })
            }
            Err(error) => Err(error.into()),
        }
    }

    pub(crate) fn guard(&self) -> Option<&ProxyGuard> {
        self.guard.as_ref()
    }
    pub(crate) fn is_corrupt(&self) -> bool {
        self.corrupt
    }

    pub(crate) fn save(&mut self, guard: ProxyGuard) -> Result<(), AppError> {
        if self.corrupt {
            return Err(AppError::SystemProxyGuardCorrupt);
        }
        let bytes =
            serde_json::to_vec_pretty(&guard).map_err(|_| AppError::SystemProxyGuardCorrupt)?;
        atomic_write(&self.path, &bytes)?;
        self.guard = Some(guard);
        Ok(())
    }

    pub(crate) fn clear(&mut self) -> Result<(), AppError> {
        if self.corrupt {
            return Err(AppError::SystemProxyGuardCorrupt);
        }
        match fs::remove_file(&self.path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        self.guard = None;
        Ok(())
    }
}
