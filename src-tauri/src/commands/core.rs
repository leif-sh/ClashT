use std::sync::Mutex;

use tauri::{AppHandle, Emitter, Manager, State};

use crate::{
    core::{CoreManager, CoreStatus},
    error::{AppError, CommandError},
    profile::ProfileService,
    proxy::{replay_selections, DelayJobRegistry, SelectionRepository},
};

const CORE_STATUS_CHANGED: &str = "core://status-changed";

#[derive(Clone, Copy)]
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
    let delay_jobs = app.state::<Mutex<DelayJobRegistry>>();
    let selections = app.state::<Mutex<SelectionRepository>>();
    let profiles = app.state::<Mutex<ProfileService>>();
    let manager = app.state::<Mutex<CoreManager>>();
    let status = {
        let mut delay_jobs = delay_jobs.lock().map_err(|_| AppError::StateUnavailable)?;
        if matches!(operation, CoreOperation::Stop | CoreOperation::Restart) {
            delay_jobs.cancel_all();
        }
        let mut selections = selections.lock().map_err(|_| AppError::StateUnavailable)?;
        let profiles = profiles.lock().map_err(|_| AppError::StateUnavailable)?;
        drop(delay_jobs);
        let mut manager = manager.lock().map_err(|_| AppError::StateUnavailable)?;
        let status = match operation {
            CoreOperation::Start => manager.start(app, true)?,
            CoreOperation::Stop => manager.stop()?,
            CoreOperation::Restart => manager.restart(app, true)?,
        };
        if manager.is_running() {
            if let Some(profile_id) = profiles.active_profile_id() {
                replay_selections(&manager, &mut selections, profile_id);
            }
        }
        status
    };

    app.emit(CORE_STATUS_CHANGED, &status)
        .and_then(|_| app.emit("proxy://catalog-changed", ()))
        .map_err(|_| AppError::StateUnavailable)?;

    Ok(status)
}
