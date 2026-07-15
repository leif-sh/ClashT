use std::{fs, path::Path};

use crate::{core::CoreManager, error::AppError, profile::storage::atomic_write};

pub(crate) trait RuntimeConfigController {
    fn is_running(&self) -> bool;
    fn reload_active_config(&mut self) -> Result<(), AppError>;
    fn mark_config_error(&mut self);
}

impl RuntimeConfigController for CoreManager {
    fn is_running(&self) -> bool {
        CoreManager::is_running(self)
    }

    fn reload_active_config(&mut self) -> Result<(), AppError> {
        CoreManager::reload_active_config(self)
    }

    fn mark_config_error(&mut self) {
        CoreManager::mark_config_error(self);
    }
}

pub(crate) struct ActiveConfigTransaction<'a> {
    active_path: &'a Path,
    previous_path: &'a Path,
    had_active: bool,
}

impl<'a> ActiveConfigTransaction<'a> {
    pub(crate) fn begin(
        active_path: &'a Path,
        previous_path: &'a Path,
        candidate_path: &Path,
    ) -> Result<Self, AppError> {
        if !candidate_path.is_file() {
            return Err(AppError::ProfileRequired);
        }
        let candidate = fs::read(candidate_path)?;
        let had_active = active_path.is_file();
        if had_active {
            atomic_write(previous_path, &fs::read(active_path)?)?;
        } else if previous_path.exists() {
            fs::remove_file(previous_path)?;
        }
        atomic_write(active_path, &candidate)?;
        Ok(Self {
            active_path,
            previous_path,
            had_active,
        })
    }

    pub(crate) fn rollback(&self) -> Result<(), AppError> {
        if self.had_active {
            if !self.previous_path.is_file() {
                return Err(AppError::ProfileRollbackFailed);
            }
            atomic_write(self.active_path, &fs::read(self.previous_path)?)
        } else if self.active_path.exists() {
            fs::remove_file(self.active_path).map_err(AppError::from)
        } else {
            Ok(())
        }
    }
}

pub(crate) fn rollback_runtime<C: RuntimeConfigController>(
    transaction: &ActiveConfigTransaction<'_>,
    controller: &mut C,
) -> Result<(), AppError> {
    if transaction.rollback().is_err()
        || (controller.is_running() && controller.reload_active_config().is_err())
    {
        controller.mark_config_error();
        return Err(AppError::ProfileRollbackFailed);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::ActiveConfigTransaction;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn restores_the_cross_profile_active_snapshot() {
        let root = tempdir().unwrap();
        let active = root.path().join("active.yaml");
        let previous = root.path().join("previous-active.yaml");
        let candidate = root.path().join("generated.yaml");
        fs::write(&active, "profile: old").unwrap();
        fs::write(&candidate, "profile: new").unwrap();

        let transaction = ActiveConfigTransaction::begin(&active, &previous, &candidate).unwrap();
        assert_eq!(fs::read_to_string(&active).unwrap(), "profile: new");
        assert_eq!(fs::read_to_string(&previous).unwrap(), "profile: old");

        transaction.rollback().unwrap();
        assert_eq!(fs::read_to_string(&active).unwrap(), "profile: old");
    }

    #[test]
    fn rollback_removes_the_first_active_config() {
        let root = tempdir().unwrap();
        let active = root.path().join("active.yaml");
        let previous = root.path().join("previous-active.yaml");
        let candidate = root.path().join("generated.yaml");
        fs::write(&candidate, "profile: first").unwrap();

        let transaction = ActiveConfigTransaction::begin(&active, &previous, &candidate).unwrap();
        transaction.rollback().unwrap();

        assert!(!active.exists());
        assert!(!previous.exists());
    }
}
