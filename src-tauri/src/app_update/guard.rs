use std::sync::Mutex;

use semver::Version;
use serde::Serialize;

use crate::{core::CoreOwner, error::AppError};

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub(crate) struct PreparedUpdateInstall {
    pub version: String,
    pub core_owner: CoreOwner,
    pub core_was_running: bool,
    pub proxy_intended: bool,
    pub tun_was_active: bool,
    pub tun_recovery_required: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum InstallState {
    Idle,
    Preparing { version: String },
    Prepared(PreparedUpdateInstall),
    Recovering { version: String },
}

pub(crate) struct UpdateInstallGuard {
    state: Mutex<InstallState>,
}

impl Default for UpdateInstallGuard {
    fn default() -> Self {
        Self {
            state: Mutex::new(InstallState::Idle),
        }
    }
}

impl UpdateInstallGuard {
    pub(crate) fn ensure_mutations_allowed(&self) -> Result<(), AppError> {
        let state = self.state.lock().map_err(|_| AppError::StateUnavailable)?;
        if matches!(*state, InstallState::Idle) {
            Ok(())
        } else {
            Err(AppError::UpdateInProgress)
        }
    }

    pub(crate) fn begin_prepare(&self, version: &str) -> Result<(), AppError> {
        let target = Version::parse(version).map_err(|_| AppError::UpdateVersionInvalid)?;
        let current = Version::parse(env!("CARGO_PKG_VERSION"))
            .map_err(|_| AppError::UpdateVersionInvalid)?;
        if target <= current {
            return Err(AppError::UpdateVersionNotNewer);
        }

        let mut state = self.state.lock().map_err(|_| AppError::StateUnavailable)?;
        if !matches!(*state, InstallState::Idle) {
            return Err(AppError::UpdateInProgress);
        }
        *state = InstallState::Preparing {
            version: version.to_owned(),
        };
        Ok(())
    }

    pub(crate) fn confirm_preparing(&self, version: &str) -> Result<(), AppError> {
        let state = self.state.lock().map_err(|_| AppError::StateUnavailable)?;
        match &*state {
            InstallState::Preparing { version: expected } if expected == version => Ok(()),
            _ => Err(AppError::UpdateStateInvalid),
        }
    }

    pub(crate) fn mark_prepared(&self, prepared: PreparedUpdateInstall) -> Result<(), AppError> {
        self.confirm_preparing(&prepared.version)?;
        let mut state = self.state.lock().map_err(|_| AppError::StateUnavailable)?;
        *state = InstallState::Prepared(prepared);
        Ok(())
    }

    pub(crate) fn cancel_prepare(&self) {
        if let Ok(mut state) = self.state.lock() {
            if matches!(*state, InstallState::Preparing { .. }) {
                *state = InstallState::Idle;
            }
        }
    }

    pub(crate) fn begin_recovery(&self) -> Result<Option<PreparedUpdateInstall>, AppError> {
        let mut state = self.state.lock().map_err(|_| AppError::StateUnavailable)?;
        match &*state {
            InstallState::Idle => Ok(None),
            InstallState::Prepared(prepared) => {
                let prepared = prepared.clone();
                *state = InstallState::Recovering {
                    version: prepared.version.clone(),
                };
                Ok(Some(prepared))
            }
            InstallState::Preparing { .. } | InstallState::Recovering { .. } => {
                Err(AppError::UpdateInProgress)
            }
        }
    }

    pub(crate) fn finish_recovery(&self) {
        if let Ok(mut state) = self.state.lock() {
            if matches!(*state, InstallState::Recovering { .. }) {
                *state = InstallState::Idle;
            }
        }
    }

    pub(crate) fn is_prepared(&self) -> bool {
        self.state
            .lock()
            .is_ok_and(|state| matches!(*state, InstallState::Prepared(_)))
    }
}

#[cfg(test)]
mod tests {
    use super::{PreparedUpdateInstall, UpdateInstallGuard};

    fn newer_version() -> String {
        let (base, prerelease) = env!("CARGO_PKG_VERSION").rsplit_once('-').unwrap();
        format!("{base}-{}", prerelease.parse::<u64>().unwrap() + 1)
    }

    #[test]
    fn requires_a_newer_version_and_blocks_mutations_during_prepare() {
        let guard = UpdateInstallGuard::default();
        assert!(guard.begin_prepare(&newer_version()).is_ok());
        assert!(guard.ensure_mutations_allowed().is_err());
        assert!(guard.begin_prepare(&newer_version()).is_err());
    }

    #[test]
    fn prepared_snapshot_can_be_recovered_once() {
        let guard = UpdateInstallGuard::default();
        let newer = newer_version();
        guard.begin_prepare(&newer).unwrap();
        let snapshot = PreparedUpdateInstall {
            version: newer,
            core_owner: crate::core::CoreOwner::Service,
            core_was_running: true,
            proxy_intended: true,
            tun_was_active: true,
            tun_recovery_required: false,
        };
        guard.mark_prepared(snapshot.clone()).unwrap();
        assert!(guard.is_prepared());
        assert_eq!(guard.begin_recovery().unwrap(), Some(snapshot));
        assert!(guard.begin_recovery().is_err());
        guard.finish_recovery();
        assert!(guard.ensure_mutations_allowed().is_ok());
    }

    #[test]
    fn rejects_same_older_and_invalid_versions() {
        let guard = UpdateInstallGuard::default();
        assert!(guard.begin_prepare(env!("CARGO_PKG_VERSION")).is_err());
        assert!(guard.begin_prepare("0.0.9").is_err());
        assert!(guard.begin_prepare("not-a-version").is_err());
    }
}
