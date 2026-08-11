use std::{path::PathBuf, sync::Mutex};

use tauri::{AppHandle, Emitter, Manager, State};
use uuid::Uuid;

use crate::{
    app_update::ensure_mutations_allowed,
    commands::tun::TunStatusDto,
    core::CoreManager,
    diagnostics::{
        self, DiagnosticExportRegistry, DiagnosticExportTaskDto, DiagnosticPreviewDto,
        DiagnosticProgressDto, DiagnosticStatusSnapshot, RoutingDiagnosticDto,
    },
    error::{AppError, CommandError},
    logging::StructuredLogService,
    monitoring::MonitoringSupervisor,
    proxy::{
        ChainRepository, ProxyReferenceKind, SpeedTestKind, SpeedTestPhase, SpeedTestRegistry,
    },
    recovery::RecoveryHistoryRepository,
    runtime::{NetworkSettingsRepository, RoutingPolicy},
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
    let network = app
        .state::<Mutex<NetworkSettingsRepository>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .get();
    let routing_update = super::routing::diagnostic_state(&app);
    let routing_overrides = super::routing_overrides::diagnostic_state(&app)?;
    let chains = app
        .state::<Mutex<ChainRepository>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .definitions();
    let active_chain = chains.iter().find(|definition| definition.enabled);
    let speed = app
        .state::<Mutex<SpeedTestRegistry>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .status();
    let routing_status = RoutingDiagnosticDto {
        schema_version: network.schema_version,
        routing_policy: match network.routing_policy {
            RoutingPolicy::Smart => "smart",
            RoutingPolicy::FollowProfile => "follow_profile",
            RoutingPolicy::GlobalProxy => "global_proxy",
            RoutingPolicy::Direct => "direct",
        },
        effective_core_mode: match network.routing_policy.mihomo_mode() {
            crate::proxy::RuntimeMode::Rule => "rule",
            crate::proxy::RuntimeMode::Global => "global",
            crate::proxy::RuntimeMode::Direct => "direct",
        },
        capture_mode: match settings.capture_mode {
            crate::tun::CaptureMode::SystemProxy => "system_proxy",
            crate::tun::CaptureMode::Tun => "tun",
        },
        dns_policy: match network.routing_policy {
            RoutingPolicy::Smart => "smart_split",
            RoutingPolicy::FollowProfile => "follow_profile",
            RoutingPolicy::GlobalProxy => "global_proxy",
            RoutingPolicy::Direct => "direct",
        },
        dns_source: if settings.capture_mode == crate::tun::CaptureMode::Tun {
            "clasht_managed_tun"
        } else if network.routing_policy == RoutingPolicy::Smart {
            "clasht_managed"
        } else {
            "profile"
        },
        active_bundle_version: routing_update.active_version,
        previous_bundle_version: routing_update.previous_version,
        last_update_attempt: routing_update.last_attempt,
        last_update_error: routing_update.last_error,
        last_rollback_succeeded: routing_update.last_rollback_succeeded,
        override_schema_version: routing_overrides.schema_version,
        override_revision: routing_overrides.revision,
        override_rule_count: routing_overrides.rule_count,
        override_group_count: routing_overrides.group_count,
        override_validation_valid: routing_overrides.validation_valid,
        override_validation_issue_count: routing_overrides.validation_issue_count,
        chain_enabled_count: chains
            .iter()
            .filter(|definition| definition.enabled)
            .count(),
        chain_dialer_kind: active_chain.map(|definition| match definition.dialer.kind {
            ProxyReferenceKind::Node => "node",
            ProxyReferenceKind::SelectGroup => "select_group",
        }),
        chain_exit_kind: active_chain.map(|definition| match definition.exit.kind {
            ProxyReferenceKind::Node => "node",
            ProxyReferenceKind::SelectGroup => "select_group",
        }),
        speed_test_kind: speed.as_ref().map(|job| match job.kind {
            SpeedTestKind::Download => "download",
        }),
        speed_test_phase: speed.as_ref().map(|job| match job.phase {
            SpeedTestPhase::Starting => "starting",
            SpeedTestPhase::Running => "running",
            SpeedTestPhase::Completed => "completed",
            SpeedTestPhase::Cancelled => "cancelled",
            SpeedTestPhase::Failed => "failed",
            SpeedTestPhase::Invalidated => "invalidated",
        }),
        speed_test_elapsed_ms: speed.as_ref().map(|job| job.elapsed_ms),
        speed_test_transferred_bytes: speed.as_ref().map(|job| job.transferred_bytes),
        speed_test_error_code: speed.as_ref().and_then(|job| job.error_code),
    };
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
            &path,
            DiagnosticStatusSnapshot {
                core: status,
                tun: tun_status,
                routing: routing_status,
                route_traffic: handle
                    .state::<MonitoringSupervisor>()
                    .connections()
                    .ok()
                    .flatten()
                    .map(|snapshot| snapshot.route_traffic),
            },
            recovery,
            client_log,
            &secret,
            &cancel,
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
