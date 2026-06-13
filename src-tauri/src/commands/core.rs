use std::sync::Mutex;

use tauri::{AppHandle, Emitter, Manager, State};

use crate::{
    core::{CoreManager, CoreStatus},
    error::{AppError, CommandError},
};

const CORE_STATUS_CHANGED: &str = "core://status-changed";

pub(crate) enum CoreOperation {
    Start,
    Stop,
    Restart,
}

#[tauri::command]
pub fn get_core_status(manager: State<'_, Mutex<CoreManager>>) -> Result<CoreStatus, CommandError> {
    let manager = manager.lock().map_err(|_| AppError::StateUnavailable)?;
    Ok(manager.status())
}

#[tauri::command]
pub async fn start_core(app: AppHandle) -> Result<CoreStatus, CommandError> {
    run_async(app, CoreOperation::Start).await
}

#[tauri::command]
pub async fn stop_core(app: AppHandle) -> Result<CoreStatus, CommandError> {
    run_async(app, CoreOperation::Stop).await
}

#[tauri::command]
pub async fn restart_core(app: AppHandle) -> Result<CoreStatus, CommandError> {
    run_async(app, CoreOperation::Restart).await
}

async fn run_async(app: AppHandle, operation: CoreOperation) -> Result<CoreStatus, CommandError> {
    tauri::async_runtime::spawn_blocking(move || run_from_app(&app, operation))
        .await
        .map_err(|_| CommandError::from(AppError::StateUnavailable))?
        .map_err(Into::into)
}

pub(crate) fn run_from_app(
    app: &AppHandle,
    operation: CoreOperation,
) -> Result<CoreStatus, AppError> {
    let manager = app.state::<Mutex<CoreManager>>();
    run_operation(app, &manager, operation)
}

fn run_operation(
    app: &AppHandle,
    manager: &Mutex<CoreManager>,
    operation: CoreOperation,
) -> Result<CoreStatus, AppError> {
    let status = {
        let mut manager = manager.lock().map_err(|_| AppError::StateUnavailable)?;
        match operation {
            CoreOperation::Start => manager.start(app, true)?,
            CoreOperation::Stop => manager.stop()?,
            CoreOperation::Restart => manager.restart(app, true)?,
        }
    };

    app.emit(CORE_STATUS_CHANGED, &status)
        .map_err(|_| AppError::StateUnavailable)?;

    Ok(status)
}
