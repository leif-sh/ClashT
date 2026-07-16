use std::sync::Mutex;
use tauri::State;

use crate::{
    error::{AppError, CommandError},
    recovery::{RecoveryHistoryRepository, RecoveryRecordDto},
};

#[tauri::command]
pub fn list_recovery_history(
    repository: State<'_, Mutex<RecoveryHistoryRepository>>,
) -> Result<Vec<RecoveryRecordDto>, CommandError> {
    Ok(repository
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .list())
}
