use std::{path::PathBuf, sync::Mutex};

use tauri::{AppHandle, Emitter, Manager, State};
use uuid::Uuid;

use crate::{
    app_update::ensure_mutations_allowed,
    commands::tun::TunStatusDto,
    core::CoreManager,
    diagnostics::{
        self, DiagnosticExportRegistry, DiagnosticExportTaskDto, DiagnosticPreviewDto,
        DiagnosticProgressDto,
    },
    error::{AppError, CommandError},
    logging::StructuredLogService,
    recovery::RecoveryHistoryRepository,
    security::ControllerSecret,
    tun::{TunOrchestrator, TunSettingsRepository},
};

const PROGRESS_EVENT: &str = "diagnostics://export-progress";

#[tauri::command]
pub fn preview_diagnostic_bundle() -> DiagnosticPreviewDto {
    diagnostics::preview()
}

#[tauri::command(async)]
pub fn export_diagnostic_bundle(
    app: AppHandle,
    destination: String,
) -> Result<DiagnosticExportTaskDto, CommandError> {
    ensure_mutations_allowed(&app)?;
    if destination.chars().any(char::is_control) || destination.len() > 32_768 {
        return Err(AppError::DiagnosticDestinationInvalid.into());
    }
    let path = PathBuf::from(destination);
    let settings = app
        .state::<Mutex<TunSettingsRepository>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .get();
    let transition = app
        .state::<Mutex<TunOrchestrator>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .status();
    let core_state = app.state::<Mutex<CoreManager>>();
    let mut core = core_state.lock().map_err(|_| AppError::StateUnavailable)?;
    let status = core.status();
    let tun_status: TunStatusDto = super::tun::tun_status_dto(
        settings,
        transition,
        core.owner(),
        core.tun_service_status(),
        super::tun::routing_assets_from_app(&app).ok(),
    );
    drop(core);
    let recovery = app
        .state::<Mutex<RecoveryHistoryRepository>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .list();
    let client_log = app.state::<StructuredLogService>().tail(256 * 1024);
    let secret = app.state::<ControllerSecret>().value().to_string();
    let registry = app.state::<DiagnosticExportRegistry>();
    let (task_id, cancel) = registry.create()?;
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _ = handle.emit(
            PROGRESS_EVENT,
            DiagnosticProgressDto {
                task_id,
                phase: "collecting",
                completed: 10,
                error_code: None,
            },
        );
        let result = diagnostics::export_bundle(
            &path, status, tun_status, recovery, client_log, &secret, &cancel,
        );
        let progress = match result {
            Ok(()) => DiagnosticProgressDto {
                task_id,
                phase: "completed",
                completed: 100,
                error_code: None,
            },
            Err(error) => {
                let code = CommandError::from(error).code;
                DiagnosticProgressDto {
                    task_id,
                    phase: "failed",
                    completed: 100,
                    error_code: Some(code),
                }
            }
        };
        let _ = handle.emit(PROGRESS_EVENT, progress);
        handle.state::<DiagnosticExportRegistry>().finish(task_id);
    });
    Ok(DiagnosticExportTaskDto { task_id })
}

#[tauri::command]
pub fn cancel_diagnostic_export(
    registry: State<'_, DiagnosticExportRegistry>,
    task_id: Uuid,
) -> Result<(), CommandError> {
    registry.cancel(task_id).map_err(Into::into)
}
