use std::{
    io::Read,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, OnceLock,
    },
    time::Duration,
};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use crate::{
    app_update::ensure_mutations_allowed,
    core::{CoreManager, CoreOwner},
    error::{AppError, CommandError},
    paths::AppPaths,
    profile::storage::atomic_write,
    routing_assets::{
        activate_candidate, active_bundle, bundle_bytes, ensure_runtime_routing_assets,
        rollback_candidate, stage_online_bundle, stage_seed_bundle, VerifiedRoutingBundle,
        ROUTING_UPDATE_URL,
    },
    runtime::{NetworkSettings, RoutingPolicy, RuntimeCoordinator, RuntimeMaterializer},
    security::ControllerSecret,
    tun::{CaptureMode, TunSettings},
};

const UPDATE_STATE_SCHEMA: u16 = 1;
const CHECK_INTERVAL_DAYS: i64 = 7;
const RETRY_INTERVAL_HOURS: i64 = 1;
const STARTUP_DELAY: Duration = Duration::from_secs(30);
const SCHEDULER_INTERVAL: Duration = Duration::from_secs(60 * 60);
const STATUS_EVENT: &str = "routing://status-changed";
const MAX_DOWNLOAD_BYTES: usize = clasht_tun_protocol::MAX_ROUTING_BUNDLE_BYTES;
static UPDATE_GATE: OnceLock<Mutex<()>> = OnceLock::new();

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct PersistedUpdateState {
    schema_version: u16,
    last_checked_at: Option<DateTime<Utc>>,
    next_check_at: DateTime<Utc>,
    last_error: Option<String>,
    last_rollback_succeeded: Option<bool>,
    operation_state: String,
}

impl Default for PersistedUpdateState {
    fn default() -> Self {
        Self {
            schema_version: UPDATE_STATE_SCHEMA,
            last_checked_at: None,
            next_check_at: Utc::now(),
            last_error: None,
            last_rollback_succeeded: None,
            operation_state: "idle".into(),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct RoutingAssetStatusDto {
    active_version: String,
    bundled_version: String,
    previous_version: Option<String>,
    last_checked_at: Option<DateTime<Utc>>,
    next_check_at: DateTime<Utc>,
    update_state: &'static str,
    last_error: Option<String>,
    last_rollback_succeeded: Option<bool>,
}

#[tauri::command(async)]
pub fn get_routing_asset_status(app: AppHandle) -> Result<RoutingAssetStatusDto, CommandError> {
    status(&app, "idle").map_err(Into::into)
}

#[tauri::command]
pub async fn check_routing_asset_update(
    app: AppHandle,
) -> Result<RoutingAssetStatusDto, CommandError> {
    ensure_mutations_allowed(&app)?;
    tauri::async_runtime::spawn_blocking(move || run_update(&app, false))
        .await
        .map_err(|_| CommandError::from(AppError::StateUnavailable))?
        .map_err(Into::into)
}

#[tauri::command]
pub async fn restore_bundled_routing_assets(
    app: AppHandle,
    confirmed: bool,
) -> Result<RoutingAssetStatusDto, CommandError> {
    ensure_mutations_allowed(&app)?;
    if !confirmed {
        return Err(AppError::RoutingAssetsRestoreConfirmationRequired.into());
    }
    tauri::async_runtime::spawn_blocking(move || run_restore(&app))
        .await
        .map_err(|_| CommandError::from(AppError::StateUnavailable))?
        .map_err(Into::into)
}

pub(crate) struct RoutingAssetScheduler {
    cancelled: Arc<AtomicBool>,
    notify: Arc<tokio::sync::Notify>,
}

impl RoutingAssetScheduler {
    pub(crate) fn start(app: AppHandle) -> Self {
        let cancelled = Arc::new(AtomicBool::new(false));
        let task_cancelled = cancelled.clone();
        let notify = Arc::new(tokio::sync::Notify::new());
        let task_notify = notify.clone();
        tauri::async_runtime::spawn(async move {
            if tokio::time::timeout(STARTUP_DELAY, task_notify.notified())
                .await
                .is_ok()
            {
                return;
            }
            while !task_cancelled.load(Ordering::Acquire) {
                let worker = app.clone();
                let _ = tauri::async_runtime::spawn_blocking(move || {
                    if load_state(&worker).next_check_at <= Utc::now() {
                        let _ = run_update(&worker, true);
                    }
                })
                .await;
                if tokio::time::timeout(SCHEDULER_INTERVAL, task_notify.notified())
                    .await
                    .is_ok()
                {
                    break;
                }
            }
        });
        Self { cancelled, notify }
    }
}

pub(crate) fn recover_startup(app: &AppHandle) -> Result<(), AppError> {
    let mut state = load_state(app);
    let candidate = app
        .state::<AppPaths>()
        .routing_assets_dir()
        .join("candidate");
    let interrupted = state.operation_state != "idle" || candidate.exists();
    if interrupted {
        crate::routing_assets::remove_bundle_directory(&candidate)?;
        state.operation_state = "idle".into();
        state.last_error = Some("routing_assets_update_interrupted".into());
        state.next_check_at = Utc::now();
        save_state(app, &state)?;
    }
    Ok(())
}

impl Drop for RoutingAssetScheduler {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
        self.notify.notify_waiters();
    }
}

fn run_update(app: &AppHandle, scheduled: bool) -> Result<RoutingAssetStatusDto, AppError> {
    ensure_mutations_allowed(app)?;
    let gate = UPDATE_GATE.get_or_init(|| Mutex::new(()));
    let _gate = gate.try_lock().map_err(|_| AppError::UpdateInProgress)?;
    set_operation_state(app, "checking")?;
    emit_status(app, "checking");
    let now = Utc::now();
    set_operation_state(app, "downloading")?;
    let result = download_bundle().and_then(|bytes| {
        set_operation_state(app, "verifying")?;
        install(app, &bytes, false)
    });
    let mut state = load_state(app);
    state.last_checked_at = Some(now);
    match result {
        Ok(()) => {
            state.next_check_at = now + chrono::Duration::days(CHECK_INTERVAL_DAYS);
            state.last_error = None;
            state.last_rollback_succeeded = None;
            state.operation_state = "idle".into();
            save_state(app, &state)?;
            let status = status(app, "success")?;
            let _ = app.emit(STATUS_EVENT, &status);
            Ok(status)
        }
        Err(AppError::RoutingAssetsVersionNotNewer) => {
            state.next_check_at = now + chrono::Duration::days(CHECK_INTERVAL_DAYS);
            state.last_error = None;
            state.operation_state = "idle".into();
            save_state(app, &state)?;
            let status = status(app, "idle")?;
            let _ = app.emit(STATUS_EVENT, &status);
            Ok(status)
        }
        Err(error) => {
            state.next_check_at = now + chrono::Duration::hours(RETRY_INTERVAL_HOURS);
            state.last_error = Some(error_code(&error).to_owned());
            state.operation_state = "idle".into();
            save_state(app, &state)?;
            emit_status(app, "error");
            if scheduled {
                Ok(status(app, "error")?)
            } else {
                Err(error)
            }
        }
    }
}

fn run_restore(app: &AppHandle) -> Result<RoutingAssetStatusDto, AppError> {
    ensure_mutations_allowed(app)?;
    let gate = UPDATE_GATE.get_or_init(|| Mutex::new(()));
    let _gate = gate.try_lock().map_err(|_| AppError::UpdateInProgress)?;
    set_operation_state(app, "verifying")?;
    emit_status(app, "updating");
    let paths = app.state::<AppPaths>();
    let result = stage_seed_bundle(app, &paths.routing_assets_dir()).and_then(|_| {
        set_operation_state(app, "committing")?;
        install_staged(app, true)
    });
    let mut state = load_state(app);
    state.operation_state = "idle".into();
    match result {
        Ok(()) => {
            state.last_error = None;
            state.last_rollback_succeeded = None;
            state.next_check_at = Utc::now() + chrono::Duration::days(CHECK_INTERVAL_DAYS);
            save_state(app, &state)?;
            let status = status(app, "success")?;
            let _ = app.emit(STATUS_EVENT, &status);
            Ok(status)
        }
        Err(error) => {
            state.last_error = Some(error_code(&error).to_owned());
            save_state(app, &state)?;
            emit_status(app, "error");
            Err(error)
        }
    }
}

fn install(app: &AppHandle, bundle: &[u8], allow_downgrade: bool) -> Result<(), AppError> {
    let paths = app.state::<AppPaths>();
    active_bundle(app, &paths.routing_assets_dir())?;
    stage_online_bundle(&paths.routing_assets_dir(), bundle)?;
    set_operation_state(app, "committing")?;
    install_staged(app, allow_downgrade)
}

fn install_staged(app: &AppHandle, allow_downgrade: bool) -> Result<(), AppError> {
    let coordinator = app.state::<Mutex<RuntimeCoordinator>>();
    let _coordinator = coordinator.lock().map_err(|_| AppError::StateUnavailable)?;
    let paths = app.state::<AppPaths>();
    let repository = paths.routing_assets_dir();
    let candidate = repository.join("candidate");
    let candidate_bundle = verify_candidate(&candidate)?;
    let validation = repository.join("validation");
    crate::routing_assets::copy_bundle_directory(&candidate, &validation)?;
    let validation_result = validate_policy_fixtures(app, &validation);
    let cleanup_result = crate::routing_assets::remove_bundle_directory(&validation);
    validation_result?;
    cleanup_result?;
    let (old_directory, old_bundle) = active_bundle(app, &repository)?;
    let old_bytes = bundle_bytes(&old_directory)?;
    let new_bytes = bundle_bytes(&candidate)?;
    let core_state = app.state::<Mutex<CoreManager>>();
    let mut core = core_state.lock().map_err(|_| AppError::StateUnavailable)?;
    let was_running = core.is_running();
    let owner = core.owner();
    let service_available = match core.tun_service_status() {
        Ok(_) => true,
        Err(AppError::TunServiceUnavailable) => false,
        Err(error) => return Err(error),
    };
    let mut service_installed = false;
    let mut local_activated = false;
    if was_running && owner == CoreOwner::Service {
        core.stop()?;
    }
    let operation = (|| {
        if service_available {
            let service_status = core.install_tun_routing_bundle(
                &new_bytes,
                &candidate_bundle.version,
                &candidate_bundle.signature,
                allow_downgrade,
            )?;
            if service_status.routing_assets_version != candidate_bundle.version {
                return Err(AppError::RoutingAssetsVersionMismatch);
            }
            service_installed = true;
        }
        activate_candidate(&repository)?;
        local_activated = true;
        ensure_runtime_routing_assets(app, &paths.runtime)?;
        if was_running {
            if owner == CoreOwner::Service {
                core.start(app, true)?;
            } else {
                core.reload_active_config()?;
            }
        }
        Ok(())
    })();
    if let Err(error) = operation {
        let mut rollback_ok = true;
        if local_activated {
            rollback_ok &= rollback_candidate(&repository).is_ok();
            rollback_ok &= ensure_runtime_routing_assets(app, &paths.runtime).is_ok();
        }
        if service_installed {
            rollback_ok &= core
                .install_tun_routing_bundle(
                    &old_bytes,
                    &old_bundle.version,
                    &old_bundle.signature,
                    true,
                )
                .is_ok();
        }
        if was_running && owner == CoreOwner::Local {
            rollback_ok &= core.reload_active_config().is_ok();
        }
        if was_running && owner == CoreOwner::Service && !core.is_running() {
            rollback_ok &= core.start(app, true).is_ok();
        }
        let mut state = load_state(app);
        state.last_rollback_succeeded = Some(rollback_ok);
        let _ = save_state(app, &state);
        return if rollback_ok {
            Err(error)
        } else {
            Err(AppError::RoutingAssetsRollbackFailed)
        };
    }
    Ok(())
}

fn verify_candidate(directory: &std::path::Path) -> Result<VerifiedRoutingBundle, AppError> {
    let version = crate::routing_assets::verify_routing_assets(directory)?;
    let signature =
        std::fs::read_to_string(directory.join("manifest.sig")).map_err(AppError::FileAccess)?;
    Ok(VerifiedRoutingBundle {
        version,
        signature: signature.trim().to_owned(),
    })
}

fn validate_policy_fixtures(app: &AppHandle, runtime: &std::path::Path) -> Result<(), AppError> {
    let source = runtime.join("routing-fixture-source.yaml");
    atomic_write(
        &source,
        b"proxies:\n  - {name: Fixture, type: socks5, server: 127.0.0.1, port: 1080}\nrules:\n  - MATCH,DIRECT\n",
    )
    .map_err(|_| AppError::RoutingAssetsInvalid)?;
    let secret = app.state::<ControllerSecret>();
    let core_state = app.state::<Mutex<CoreManager>>();
    let core = core_state.lock().map_err(|_| AppError::StateUnavailable)?;
    for policy in [
        RoutingPolicy::Smart,
        RoutingPolicy::FollowProfile,
        RoutingPolicy::GlobalProxy,
        RoutingPolicy::Direct,
    ] {
        let candidate = runtime.join(format!("routing-fixture-{policy:?}.yaml"));
        let settings = NetworkSettings {
            routing_policy: policy,
            ..NetworkSettings::default()
        };
        let tun = TunSettings {
            capture_mode: CaptureMode::Tun,
            ..TunSettings::default()
        };
        RuntimeMaterializer::materialize(&source, &candidate, &settings, &tun, secret.value())?;
        core.test_config_in_runtime(app, runtime, &candidate)?;
        let _ = std::fs::remove_file(candidate);
    }
    let _ = std::fs::remove_file(source);
    Ok(())
}

fn download_bundle() -> Result<Vec<u8>, AppError> {
    let client = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() >= 3 || !allowed_download_url(attempt.url()) {
                attempt.stop()
            } else {
                attempt.follow()
            }
        }))
        .build()
        .map_err(|_| AppError::RoutingAssetsUpdateUnavailable)?;
    let response = client
        .get(ROUTING_UPDATE_URL)
        .header(reqwest::header::ACCEPT, "application/zip")
        .send()
        .map_err(|_| AppError::RoutingAssetsUpdateUnavailable)?;
    if !response.status().is_success()
        || response
            .content_length()
            .is_some_and(|length| length == 0 || length > MAX_DOWNLOAD_BYTES as u64)
    {
        return Err(AppError::RoutingAssetsUpdateUnavailable);
    }
    let mut bytes = Vec::with_capacity(
        response
            .content_length()
            .unwrap_or(0)
            .min(MAX_DOWNLOAD_BYTES as u64) as usize,
    );
    response
        .take(MAX_DOWNLOAD_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| AppError::RoutingAssetsUpdateUnavailable)?;
    if bytes.is_empty() || bytes.len() > MAX_DOWNLOAD_BYTES {
        return Err(AppError::RoutingAssetsUpdateUnavailable);
    }
    Ok(bytes)
}

fn allowed_download_url(url: &reqwest::Url) -> bool {
    url.scheme() == "https"
        && matches!(
            url.host_str(),
            Some(
                "github.com"
                    | "objects.githubusercontent.com"
                    | "release-assets.githubusercontent.com"
            )
        )
}

fn status(app: &AppHandle, update_state: &'static str) -> Result<RoutingAssetStatusDto, AppError> {
    let paths = app.state::<AppPaths>();
    let (_, active) = active_bundle(app, &paths.routing_assets_dir())?;
    let resources = app
        .path()
        .resource_dir()
        .map_err(|_| AppError::RoutingAssetsInvalid)?;
    let bundled_version = crate::routing_assets::verify_routing_assets(&resources.join("routing"))?;
    let previous_version =
        crate::routing_assets::verify_routing_assets(&paths.routing_assets_dir().join("previous"))
            .ok();
    let state = load_state(app);
    Ok(RoutingAssetStatusDto {
        active_version: active.version,
        bundled_version,
        previous_version,
        last_checked_at: state.last_checked_at,
        next_check_at: state.next_check_at,
        update_state,
        last_error: state.last_error,
        last_rollback_succeeded: state.last_rollback_succeeded,
    })
}

fn load_state(app: &AppHandle) -> PersistedUpdateState {
    let path = app.state::<AppPaths>().routing_update_state_file();
    std::fs::read(&path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<PersistedUpdateState>(&bytes).ok())
        .filter(|state| state.schema_version == UPDATE_STATE_SCHEMA)
        .unwrap_or_default()
}

pub(crate) struct RoutingUpdateDiagnosticState {
    pub(crate) active_version: Option<String>,
    pub(crate) previous_version: Option<String>,
    pub(crate) last_attempt: Option<DateTime<Utc>>,
    pub(crate) last_error: Option<String>,
    pub(crate) last_rollback_succeeded: Option<bool>,
}

pub(crate) fn diagnostic_state(app: &AppHandle) -> RoutingUpdateDiagnosticState {
    let paths = app.state::<AppPaths>();
    let active =
        crate::routing_assets::verify_routing_assets(&paths.routing_assets_dir().join("active"))
            .ok();
    let previous =
        crate::routing_assets::verify_routing_assets(&paths.routing_assets_dir().join("previous"))
            .ok();
    let state = load_state(app);
    RoutingUpdateDiagnosticState {
        active_version: active,
        previous_version: previous,
        last_attempt: state.last_checked_at,
        last_error: state.last_error,
        last_rollback_succeeded: state.last_rollback_succeeded,
    }
}

fn save_state(app: &AppHandle, state: &PersistedUpdateState) -> Result<(), AppError> {
    let bytes = serde_json::to_vec_pretty(state).map_err(|_| AppError::RoutingAssetsInvalid)?;
    atomic_write(&app.state::<AppPaths>().routing_update_state_file(), &bytes)
}

fn set_operation_state(app: &AppHandle, operation: &str) -> Result<(), AppError> {
    let mut state = load_state(app);
    state.operation_state = operation.to_owned();
    save_state(app, &state)
}

fn emit_status(app: &AppHandle, state: &'static str) {
    if let Ok(status) = status(app, state) {
        let _ = app.emit(STATUS_EVENT, status);
    }
}

fn error_code(error: &AppError) -> &'static str {
    match error {
        AppError::RoutingAssetsInvalid => "routing_assets_invalid",
        AppError::RoutingAssetsVersionMismatch => "routing_assets_version_mismatch",
        AppError::RoutingAssetsVersionNotNewer => "routing_assets_version_not_newer",
        AppError::RoutingAssetsRollbackFailed => "routing_assets_rollback_failed",
        _ => "routing_assets_update_unavailable",
    }
}

#[cfg(test)]
mod tests {
    use super::allowed_download_url;

    #[test]
    fn routing_download_redirects_stay_on_the_fixed_https_allowlist() {
        assert!(allowed_download_url(
            &"https://github.com/leif-sh/clashT/releases/download/routing-channel/routing-bundle.zip"
                .parse()
                .unwrap()
        ));
        assert!(allowed_download_url(
            &"https://release-assets.githubusercontent.com/object"
                .parse()
                .unwrap()
        ));
        assert!(!allowed_download_url(
            &"http://github.com/leif-sh/clashT/routing-bundle.zip"
                .parse()
                .unwrap()
        ));
        assert!(!allowed_download_url(
            &"https://example.com/routing-bundle.zip".parse().unwrap()
        ));
    }
}
