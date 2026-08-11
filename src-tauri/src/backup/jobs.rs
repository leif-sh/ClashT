use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};

use uuid::Uuid;

use crate::error::AppError;

#[derive(Clone)]
struct ActiveJob {
    id: Uuid,
    cancelled: Arc<AtomicBool>,
}

#[derive(Default)]
pub(crate) struct BackupJobRegistry {
    active: Mutex<Option<ActiveJob>>,
}

impl BackupJobRegistry {
    pub(crate) fn begin(&self) -> Result<(Uuid, Arc<AtomicBool>), AppError> {
        let mut active = self.active.lock().map_err(|_| AppError::StateUnavailable)?;
        if active.is_some() {
            return Err(AppError::BackupInProgress);
        }
        let id = Uuid::new_v4();
        let cancelled = Arc::new(AtomicBool::new(false));
        *active = Some(ActiveJob {
            id,
            cancelled: cancelled.clone(),
        });
        Ok((id, cancelled))
    }

    pub(crate) fn finish(&self, id: Uuid) {
        if let Ok(mut active) = self.active.lock() {
            if active.as_ref().is_some_and(|job| job.id == id) {
                *active = None;
            }
        }
    }

    pub(crate) fn cancel(&self, id: Uuid) -> Result<(), AppError> {
        let active = self.active.lock().map_err(|_| AppError::StateUnavailable)?;
        let job = active
            .as_ref()
            .filter(|job| job.id == id)
            .ok_or(AppError::BackupInvalid)?;
        job.cancelled.store(true, Ordering::Release);
        Ok(())
    }
}
