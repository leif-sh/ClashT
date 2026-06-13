use std::sync::Mutex;

use tauri::State;

use crate::{
    core::{CoreManager, CorePhase, CoreStatus},
    error::{AppError, CommandError},
};

#[tauri::command]
pub fn get_core_status(manager: State<'_, Mutex<CoreManager>>) -> Result<CoreStatus, CommandError> {
    let manager = manager.lock().map_err(|_| AppError::StateUnavailable)?;
    Ok(manager.status())
}

#[tauri::command]
pub fn simulate_core_transition(
    target: CorePhase,
    manager: State<'_, Mutex<CoreManager>>,
) -> Result<CoreStatus, CommandError> {
    let mut manager = manager.lock().map_err(|_| AppError::StateUnavailable)?;
    manager.transition(target).map_err(Into::into)
}
