use std::{
    collections::BTreeSet,
    str::FromStr,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex,
    },
};

use chrono::Utc;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use uuid::Uuid;

use crate::{
    app_update::ensure_mutations_allowed,
    core::{adapter::RuntimeCoreAdapter, CoreManager},
    error::{AppError, CommandError},
    profile::{ProfileId, ProfileService},
    proxy::{
        execute_bounded, run_download_speed_test, validate_speed_test_url, CatalogSource,
        ConcurrencyGate, DelayJobRegistry, OfflineCatalog, ProxyCatalog, SelectionRepository,
        SpeedTestJobDto, SpeedTestPhase, SpeedTestRegistry, MAX_DOWNLOAD_BYTES, MIN_DOWNLOAD_BYTES,
    },
};

const CATALOG_CHANGED: &str = "proxy://catalog-changed";
const SELECTION_CHANGED: &str = "proxy://selection-changed";
const DELAY_PROGRESS: &str = "proxy://delay-progress";
const DELAY_FINISHED: &str = "proxy://delay-finished";
const SPEED_TEST_PROGRESS: &str = "proxy://speed-test-progress";
const MAX_IDENTIFIER_CHARS: usize = 255;

#[derive(Debug, Deserialize)]
pub struct SelectProxyInput {
    pub(crate) profile_id: String,
    pub(crate) group: String,
    pub(crate) node: String,
}

#[derive(Debug, Serialize)]
pub struct SelectionResult {
    pending_apply: bool,
}

#[derive(Debug, Deserialize)]
pub struct TestProxyDelayInput {
    profile_id: String,
    node: String,
}

#[derive(Debug, Deserialize)]
pub struct StartDelayTestInput {
    profile_id: String,
    group: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct StartDownloadSpeedTestInput {
    profile_id: String,
    url: String,
    max_bytes: u64,
    confirmed: bool,
}

#[derive(Debug, Serialize)]
pub struct DelayResultDto {
    node: String,
    status: &'static str,
    delay_ms: Option<u32>,
    error_code: Option<&'static str>,
}

#[derive(Debug, Serialize)]
pub struct DelayJobDto {
    job_id: String,
    profile_id: String,
    total: usize,
}

#[derive(Clone, Debug, Serialize)]
struct DelayProgressEvent {
    job_id: String,
    profile_id: String,
    node: String,
    status: &'static str,
    delay_ms: Option<u32>,
    error_code: Option<&'static str>,
    completed: usize,
    total: usize,
}

#[derive(Clone, Debug, Serialize)]
struct DelayFinishedEvent {
    job_id: String,
    profile_id: String,
    status: &'static str,
    started: usize,
    completed: usize,
    total: usize,
}

#[tauri::command]
pub(crate) async fn get_proxy_catalog(app: AppHandle) -> Result<ProxyCatalog, CommandError> {
    tauri::async_runtime::spawn_blocking(move || catalog_from_app(&app))
        .await
        .map_err(|_| CommandError::from(AppError::StateUnavailable))?
        .map_err(Into::into)
}

#[tauri::command]
pub(crate) async fn select_proxy(
    app: AppHandle,
    input: SelectProxyInput,
) -> Result<SelectionResult, CommandError> {
    ensure_mutations_allowed(&app)?;
    let profile_id =
        ProfileId::from_str(&input.profile_id).map_err(|_| AppError::ProfileNotFound)?;
    validate_identifier(&input.group)?;
    validate_identifier(&input.node)?;
    let event_app = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let selections_state = app.state::<Mutex<SelectionRepository>>();
        let profiles_state = app.state::<Mutex<ProfileService>>();
        let core_state = app.state::<Mutex<CoreManager>>();
        let mut selections = selections_state
            .lock()
            .map_err(|_| AppError::StateUnavailable)?;
        let profiles = profiles_state
            .lock()
            .map_err(|_| AppError::StateUnavailable)?;
        if profiles.active_profile_id() != Some(profile_id) {
            return Err(AppError::ProfileNotFound);
        }
        let core = core_state.lock().map_err(|_| AppError::StateUnavailable)?;
        let groups = if core.is_running() {
            core.proxy_groups()?
        } else {
            OfflineCatalog::load(
                &profiles.generated_config_path(profile_id)?,
                &selections.get(profile_id).groups,
            )?
        };
        let group = groups
            .iter()
            .find(|candidate| candidate.name == input.group)
            .ok_or(AppError::ProxyGroupNotFound)?;
        if !group.selectable {
            return Err(AppError::ProxyGroupNotSelectable);
        }
        if !group
            .nodes
            .iter()
            .any(|candidate| candidate.name == input.node)
        {
            return Err(AppError::ProxyNodeNotFound);
        }
        let pending_apply = !core.is_running();
        if !pending_apply {
            core.select_proxy(&input.group, &input.node)?;
        }
        selections.record(profile_id, &input.group, &input.node, Utc::now())?;
        Ok::<_, AppError>(SelectionResult { pending_apply })
    })
    .await
    .map_err(|_| CommandError::from(AppError::StateUnavailable))??;

    event_app
        .emit(SELECTION_CHANGED, &result)
        .and_then(|_| event_app.emit(CATALOG_CHANGED, ()))
        .map_err(|_| AppError::StateUnavailable)?;
    Ok(result)
}

#[tauri::command]
pub(crate) async fn test_proxy_delay(
    app: AppHandle,
    input: TestProxyDelayInput,
) -> Result<DelayResultDto, CommandError> {
    ensure_mutations_allowed(&app)?;
    let profile_id =
        ProfileId::from_str(&input.profile_id).map_err(|_| AppError::ProfileNotFound)?;
    validate_identifier(&input.node)?;
    tauri::async_runtime::spawn_blocking(move || {
        let gate = app
            .state::<Mutex<DelayJobRegistry>>()
            .lock()
            .map_err(|_| AppError::StateUnavailable)?
            .gate();
        let profiles = app.state::<Mutex<ProfileService>>();
        let core = app.state::<Mutex<CoreManager>>();
        let profiles = profiles.lock().map_err(|_| AppError::StateUnavailable)?;
        if profiles.active_profile_id() != Some(profile_id) {
            return Err(AppError::ProfileNotFound);
        }
        let core = core.lock().map_err(|_| AppError::StateUnavailable)?;
        if !core
            .proxy_groups()?
            .iter()
            .any(|group| group.nodes.iter().any(|node| node.name == input.node))
        {
            return Err(AppError::ProxyNodeNotFound);
        }
        let adapter = core.delay_adapter()?;
        drop(core);
        drop(profiles);
        let node = input.node;
        let result = gate.test_delay(&adapter, &node);
        Ok::<_, AppError>(delay_dto(node, result))
    })
    .await
    .map_err(|_| CommandError::from(AppError::StateUnavailable))?
    .map_err(Into::into)
}

#[tauri::command]
pub(crate) async fn start_delay_test(
    app: AppHandle,
    input: StartDelayTestInput,
) -> Result<DelayJobDto, CommandError> {
    ensure_mutations_allowed(&app)?;
    let profile_id =
        ProfileId::from_str(&input.profile_id).map_err(|_| AppError::ProfileNotFound)?;
    if let Some(group) = &input.group {
        validate_identifier(group)?;
    }
    let setup_app = app.clone();
    let group = input.group;
    let (job_id, cancellation, gate, adapter, targets) =
        tauri::async_runtime::spawn_blocking(move || {
            let adapter = {
                let profiles = setup_app.state::<Mutex<ProfileService>>();
                let core = setup_app.state::<Mutex<CoreManager>>();
                let profiles = profiles.lock().map_err(|_| AppError::StateUnavailable)?;
                if profiles.active_profile_id() != Some(profile_id) {
                    return Err(AppError::ProfileNotFound);
                }
                let adapter = core
                    .lock()
                    .map_err(|_| AppError::StateUnavailable)?
                    .delay_adapter()?;
                adapter
            };
            let groups = adapter.proxy_groups()?;
            let selected_groups = match &group {
                Some(name) => vec![groups
                    .iter()
                    .find(|group| &group.name == name)
                    .ok_or(AppError::ProxyGroupNotFound)?],
                None => groups.iter().collect(),
            };
            let targets = selected_groups
                .into_iter()
                .flat_map(|group| group.nodes.iter().map(|node| node.name.clone()))
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect::<Vec<_>>();
            if targets.is_empty() {
                return Err(AppError::ProxyNodeNotFound);
            }
            let registry = setup_app.state::<Mutex<DelayJobRegistry>>();
            let profiles = setup_app.state::<Mutex<ProfileService>>();
            let core = setup_app.state::<Mutex<CoreManager>>();
            let mut registry = registry.lock().map_err(|_| AppError::StateUnavailable)?;
            let profiles = profiles.lock().map_err(|_| AppError::StateUnavailable)?;
            if profiles.active_profile_id() != Some(profile_id) {
                return Err(AppError::ProfileNotFound);
            }
            if !core
                .lock()
                .map_err(|_| AppError::StateUnavailable)?
                .is_running()
            {
                return Err(AppError::CoreNotRunning);
            }
            let (job_id, cancellation, gate) = registry.begin(profile_id);
            Ok::<_, AppError>((job_id, cancellation, gate, adapter, targets))
        })
        .await
        .map_err(|_| CommandError::from(AppError::StateUnavailable))??;
    let total = targets.len();
    let worker_app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        run_delay_job(
            worker_app,
            job_id,
            profile_id,
            targets,
            adapter,
            cancellation,
            gate,
        )
    });
    Ok(DelayJobDto {
        job_id: job_id.to_string(),
        profile_id: profile_id.to_string(),
        total,
    })
}

#[tauri::command]
pub(crate) fn cancel_delay_test(app: AppHandle, job_id: String) -> Result<(), CommandError> {
    ensure_mutations_allowed(&app)?;
    let job_id = Uuid::parse_str(&job_id).map_err(|_| AppError::DelayJobNotFound)?;
    app.state::<Mutex<DelayJobRegistry>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .cancel(job_id)?;
    Ok(())
}

#[tauri::command]
pub(crate) async fn start_download_speed_test(
    app: AppHandle,
    input: StartDownloadSpeedTestInput,
) -> Result<SpeedTestJobDto, CommandError> {
    ensure_mutations_allowed(&app)?;
    if !input.confirmed || !(MIN_DOWNLOAD_BYTES..=MAX_DOWNLOAD_BYTES).contains(&input.max_bytes) {
        return Err(AppError::SpeedTestUrlInvalid.into());
    }
    let profile_id =
        ProfileId::from_str(&input.profile_id).map_err(|_| AppError::ProfileNotFound)?;
    let url = validate_speed_test_url(&input.url)?;
    let setup_app = app.clone();
    let (job_id, cancellation, selection_snapshot) =
        tauri::async_runtime::spawn_blocking(move || {
            let profiles = setup_app.state::<Mutex<ProfileService>>();
            let profiles = profiles.lock().map_err(|_| AppError::StateUnavailable)?;
            if profiles.active_profile_id() != Some(profile_id) {
                return Err(AppError::ProfileNotFound);
            }
            if !setup_app
                .state::<Mutex<CoreManager>>()
                .lock()
                .map_err(|_| AppError::StateUnavailable)?
                .is_running()
            {
                return Err(AppError::CoreNotRunning);
            }
            let selection_snapshot = setup_app
                .state::<Mutex<SelectionRepository>>()
                .lock()
                .map_err(|_| AppError::StateUnavailable)?
                .get(profile_id);
            let (job_id, cancellation) = setup_app
                .state::<Mutex<SpeedTestRegistry>>()
                .lock()
                .map_err(|_| AppError::StateUnavailable)?
                .begin()?;
            Ok::<_, AppError>((job_id, cancellation, selection_snapshot))
        })
        .await
        .map_err(|_| CommandError::from(AppError::StateUnavailable))??;
    let initial = app
        .state::<Mutex<SpeedTestRegistry>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .status()
        .ok_or(AppError::SpeedTestJobNotFound)?;
    let worker_app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let result = run_download_speed_test(
            url,
            input.max_bytes,
            &cancellation,
            |transferred_bytes, elapsed_ms, bytes_per_second| {
                let job = SpeedTestJobDto {
                    job_id,
                    kind: crate::proxy::SpeedTestKind::Download,
                    phase: SpeedTestPhase::Running,
                    elapsed_ms,
                    transferred_bytes,
                    bytes_per_second: Some(bytes_per_second),
                    error_code: None,
                };
                if let Ok(mut registry) = worker_app.state::<Mutex<SpeedTestRegistry>>().lock() {
                    registry.update(job.clone());
                }
                let _ = worker_app.emit(SPEED_TEST_PROGRESS, &job);
            },
        );
        let selection_unchanged = worker_app
            .state::<Mutex<SelectionRepository>>()
            .lock()
            .map(|repository| repository.get(profile_id) == selection_snapshot)
            .unwrap_or(false);
        let (phase, transferred_bytes, elapsed_ms, bytes_per_second, error_code) = match result {
            Ok((bytes, elapsed, rate)) if selection_unchanged => {
                (SpeedTestPhase::Completed, bytes, elapsed, Some(rate), None)
            }
            Ok((bytes, elapsed, rate)) => (
                SpeedTestPhase::Invalidated,
                bytes,
                elapsed,
                Some(rate),
                Some(CommandError::from(AppError::SpeedTestInvalidated).code),
            ),
            Err(AppError::SpeedTestCancelled) => (
                SpeedTestPhase::Cancelled,
                0,
                0,
                None,
                Some("speed_test_cancelled"),
            ),
            Err(error) => (
                SpeedTestPhase::Failed,
                0,
                0,
                None,
                Some(CommandError::from(error).code),
            ),
        };
        let job = SpeedTestJobDto {
            job_id,
            kind: crate::proxy::SpeedTestKind::Download,
            phase,
            elapsed_ms,
            transferred_bytes,
            bytes_per_second,
            error_code,
        };
        if let Ok(mut registry) = worker_app.state::<Mutex<SpeedTestRegistry>>().lock() {
            registry.finish(job.clone());
        }
        let _ = worker_app.emit(SPEED_TEST_PROGRESS, job);
    });
    Ok(initial)
}

#[tauri::command]
pub(crate) fn cancel_speed_test(app: AppHandle, job_id: String) -> Result<(), CommandError> {
    ensure_mutations_allowed(&app)?;
    let id = Uuid::parse_str(&job_id).map_err(|_| AppError::SpeedTestJobNotFound)?;
    app.state::<Mutex<SpeedTestRegistry>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .cancel(id)?;
    Ok(())
}

#[tauri::command]
pub(crate) fn get_speed_test_status(
    app: AppHandle,
) -> Result<Option<SpeedTestJobDto>, CommandError> {
    Ok(app
        .state::<Mutex<SpeedTestRegistry>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .status())
}

fn run_delay_job(
    app: AppHandle,
    job_id: Uuid,
    profile_id: ProfileId,
    targets: Vec<String>,
    adapter: crate::core::adapter::MihomoAdapter,
    cancellation: Arc<std::sync::atomic::AtomicBool>,
    gate: Arc<ConcurrencyGate>,
) {
    let total = targets.len();
    let completed = AtomicUsize::new(0);
    let summary = execute_bounded(targets, &adapter, &cancellation, &gate, |node, result| {
        let result = delay_dto(node.clone(), result);
        let completed = completed.fetch_add(1, Ordering::AcqRel) + 1;
        let _ = app.emit(
            DELAY_PROGRESS,
            DelayProgressEvent {
                job_id: job_id.to_string(),
                profile_id: profile_id.to_string(),
                node,
                status: result.status,
                delay_ms: result.delay_ms,
                error_code: result.error_code,
                completed,
                total,
            },
        );
    });
    if let Ok(mut registry) = app.state::<Mutex<DelayJobRegistry>>().lock() {
        registry.finish(job_id);
    }
    let _ = app.emit(
        DELAY_FINISHED,
        DelayFinishedEvent {
            job_id: job_id.to_string(),
            profile_id: profile_id.to_string(),
            status: if summary.cancelled {
                "cancelled"
            } else {
                "completed"
            },
            started: summary.started,
            completed: summary.completed,
            total,
        },
    );
}

fn delay_dto(node: String, result: Result<crate::proxy::DelayResult, AppError>) -> DelayResultDto {
    match result {
        Ok(result) => DelayResultDto {
            node,
            status: "available",
            delay_ms: Some(result.delay_ms),
            error_code: None,
        },
        Err(error) => {
            let error = CommandError::from(error);
            DelayResultDto {
                node,
                status: if error.code == "delay_test_timeout" {
                    "timeout"
                } else {
                    "failed"
                },
                delay_ms: None,
                error_code: Some(error.code),
            }
        }
    }
}

fn catalog_from_app(app: &AppHandle) -> Result<ProxyCatalog, AppError> {
    let selections = app.state::<Mutex<SelectionRepository>>();
    let profiles = app.state::<Mutex<ProfileService>>();
    let core = app.state::<Mutex<CoreManager>>();
    let mut selections = selections.lock().map_err(|_| AppError::StateUnavailable)?;
    let profiles = profiles.lock().map_err(|_| AppError::StateUnavailable)?;
    let profile_id = profiles
        .active_profile_id()
        .ok_or(AppError::ProfileRequired)?;
    let core = core.lock().map_err(|_| AppError::StateUnavailable)?;
    let (source, groups) = if core.is_running() {
        (CatalogSource::Controller, core.proxy_groups()?)
    } else {
        (
            CatalogSource::ValidatedConfig,
            OfflineCatalog::load(
                &profiles.generated_config_path(profile_id)?,
                &selections.get(profile_id).groups,
            )?,
        )
    };
    selections.retain_valid(profile_id, &groups)?;
    Ok(ProxyCatalog {
        profile_id: profile_id.to_string(),
        source,
        core_running: core.is_running(),
        groups,
        fetched_at: Utc::now().to_rfc3339(),
    })
}

fn validate_identifier(value: &str) -> Result<(), AppError> {
    let count = value.chars().count();
    if count == 0 || count > MAX_IDENTIFIER_CHARS || value.chars().any(char::is_control) {
        return Err(AppError::ProxyNodeNotFound);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{delay_dto, validate_identifier};
    use crate::{error::AppError, proxy::DelayResult};

    #[test]
    fn rejects_empty_oversized_and_control_character_identifiers() {
        assert!(validate_identifier("").is_err());
        assert!(validate_identifier(&"x".repeat(256)).is_err());
        assert!(validate_identifier("node\nname").is_err());
        assert!(validate_identifier("正常节点").is_ok());
    }

    #[test]
    fn delay_results_expose_only_discrete_status_and_stable_error_codes() {
        let available =
            serde_json::to_value(delay_dto("Node".into(), Ok(DelayResult { delay_ms: 42 })))
                .unwrap();
        assert_eq!(available["status"], "available");
        assert_eq!(available["delay_ms"], 42);

        let timeout =
            serde_json::to_value(delay_dto("Node".into(), Err(AppError::DelayTestTimeout)))
                .unwrap();
        assert_eq!(timeout["status"], "timeout");
        assert_eq!(timeout["error_code"], "delay_test_timeout");
        assert!(timeout.get("controller_response").is_none());
    }
}
