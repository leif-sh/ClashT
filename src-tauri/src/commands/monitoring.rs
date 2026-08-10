use std::sync::Mutex;
use tauri::{AppHandle, Manager, State};
use uuid::Uuid;

use crate::{
    core::CoreManager,
    error::{AppError, CommandError},
    monitoring::{
        ApplicationResourceMonitor, ApplicationResourceSnapshotDto, CloseAllConfirmationDto,
        ConnectionSnapshotDto, CoreLogEntryDto, CoreLogLevel, MonitoringStatusDto,
        MonitoringStream, MonitoringSubscriptionDto, MonitoringSupervisor, TrafficSampleDto,
    },
};

#[tauri::command]
pub fn get_application_resource_snapshot(
    monitor: State<'_, Mutex<ApplicationResourceMonitor>>,
) -> Result<ApplicationResourceSnapshotDto, CommandError> {
    monitor
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .sample()
        .map_err(Into::into)
}

#[tauri::command]
pub fn get_monitoring_status(
    supervisor: State<'_, MonitoringSupervisor>,
) -> Result<MonitoringStatusDto, CommandError> {
    supervisor.status().map_err(Into::into)
}
#[tauri::command(async)]
pub fn start_monitoring(
    app: AppHandle,
    streams: Vec<MonitoringStream>,
) -> Result<MonitoringSubscriptionDto, CommandError> {
    let adapter = app
        .state::<Mutex<CoreManager>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .monitoring_adapter()
        .ok();
    app.state::<MonitoringSupervisor>()
        .start(app.clone(), adapter, streams)
        .map_err(Into::into)
}
#[tauri::command]
pub fn stop_monitoring(
    supervisor: State<'_, MonitoringSupervisor>,
    consumer_id: Uuid,
) -> Result<(), CommandError> {
    supervisor.stop(consumer_id).map_err(Into::into)
}
#[tauri::command]
pub fn get_traffic_snapshot(
    supervisor: State<'_, MonitoringSupervisor>,
) -> Result<Vec<TrafficSampleDto>, CommandError> {
    supervisor.traffic().map_err(Into::into)
}
#[tauri::command]
pub fn get_connection_snapshot(
    supervisor: State<'_, MonitoringSupervisor>,
) -> Result<Option<ConnectionSnapshotDto>, CommandError> {
    supervisor.connections().map_err(Into::into)
}
#[tauri::command]
pub fn get_core_log_snapshot(
    supervisor: State<'_, MonitoringSupervisor>,
) -> Result<Vec<CoreLogEntryDto>, CommandError> {
    supervisor.logs().map_err(Into::into)
}
#[tauri::command]
pub fn set_core_log_level(
    supervisor: State<'_, MonitoringSupervisor>,
    level: CoreLogLevel,
) -> Result<(), CommandError> {
    supervisor.set_log_level(level).map_err(Into::into)
}
#[tauri::command]
pub async fn close_connection(
    app: AppHandle,
    session_id: Uuid,
    connection_id: String,
) -> Result<(), CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        close_connection_from_app(&app, session_id, connection_id)
    })
    .await
    .map_err(|_| CommandError::from(AppError::StateUnavailable))?
    .map_err(Into::into)
}

fn close_connection_from_app(
    app: &AppHandle,
    session_id: Uuid,
    connection_id: String,
) -> Result<(), AppError> {
    if connection_id.is_empty()
        || connection_id.len() > 256
        || connection_id.chars().any(char::is_control)
    {
        return Err(AppError::ConnectionNotFound);
    }
    let supervisor = app.state::<MonitoringSupervisor>();
    let snapshot = supervisor
        .connections()?
        .ok_or(AppError::ConnectionNotFound)?;
    if snapshot.session_id != session_id {
        return Err(AppError::MonitoringSessionStale);
    }
    if !snapshot
        .connections
        .iter()
        .any(|item| item.id == connection_id)
    {
        return Err(AppError::ConnectionNotFound);
    }
    let adapter = app
        .state::<Mutex<CoreManager>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .monitoring_adapter()?;
    adapter.close_connection(Some(&connection_id))?;
    for _ in 0..10 {
        if !adapter
            .connection_ids()?
            .iter()
            .any(|id| id == &connection_id)
        {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    Err(AppError::ConnectionCloseUnconfirmed)
}

#[tauri::command]
pub fn prepare_close_all_connections(
    supervisor: State<'_, MonitoringSupervisor>,
    session_id: Uuid,
) -> Result<CloseAllConfirmationDto, CommandError> {
    supervisor.prepare_close_all(session_id).map_err(Into::into)
}

#[tauri::command]
pub async fn close_all_connections(
    app: AppHandle,
    session_id: Uuid,
    confirmation_token: Uuid,
) -> Result<(), CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        close_all_connections_from_app(&app, session_id, confirmation_token)
    })
    .await
    .map_err(|_| CommandError::from(AppError::StateUnavailable))?
    .map_err(Into::into)
}

fn close_all_connections_from_app(
    app: &AppHandle,
    session_id: Uuid,
    confirmation_token: Uuid,
) -> Result<(), AppError> {
    app.state::<MonitoringSupervisor>()
        .consume_close_all(session_id, confirmation_token)?;
    let adapter = app
        .state::<Mutex<CoreManager>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .monitoring_adapter()?;
    adapter.close_connection(None)?;
    for _ in 0..10 {
        if adapter.connection_ids()?.is_empty() {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    Err(AppError::ConnectionCloseUnconfirmed)
}
