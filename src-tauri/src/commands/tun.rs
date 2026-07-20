use std::sync::Mutex;

use tauri::State;

use crate::{
    error::{AppError, CommandError},
    tun::{TunOrchestrator, TunTransitionStatus},
};

#[tauri::command]
pub fn get_tun_transition_status(
    orchestrator: State<'_, Mutex<TunOrchestrator>>,
) -> Result<TunTransitionStatus, CommandError> {
    let orchestrator = orchestrator
        .lock()
        .map_err(|_| AppError::StateUnavailable)?;
    Ok(orchestrator.status())
}
