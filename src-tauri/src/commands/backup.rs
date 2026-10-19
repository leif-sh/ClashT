use std::{path::PathBuf, sync::atomic::Ordering};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::backup::webdav::{self, WebDavSettings, WebDavSnapshot};
use crate::{
    backup::{
        commit_prepared, export_encrypted, finish_restore, jobs::BackupJobRegistry,
        prepare_restore, preview_encrypted, rollback_prepared, BackupRestorePreview,
    },
    commands::{
        core::{run_from_app, CoreOperation},
        tun::{disable_tun_for_restore, restore_persisted_tun_from_app},
    },
    core::{CoreManager, CoreOwner, CorePhase, CoreStatus},
    error::{AppError, CommandError},
    paths::AppPaths,
    profile::{storage::atomic_write, ProfileService},
    proxy::{ChainRepository, SelectionRepository},
    routing_overrides::RoutingOverrideRepository,
    runtime::{NetworkSettingsRepository, RuntimeMaterializer},
    security::ControllerSecret,
    settings::SettingsRepository,
    tun::{CaptureMode, TunSettingsRepository},
};

const PROGRESS_EVENT: &str = "backup://job-progress";

#[derive(Clone, Serialize)]
struct BackupProgress {
    job_id: Uuid,
    stage: &'static str,
    cancellable: bool,
}

#[derive(Serialize)]
pub struct BackupJobResult {
    job_id: Uuid,
    preview: BackupRestorePreview,
}

#[tauri::command]
pub async fn export_encrypted_backup(
    app: AppHandle,
    destination: String,
    password: String,
) -> Result<BackupJobResult, CommandError> {
    let event_app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let registry = app.state::<BackupJobRegistry>();
        let (job_id, cancelled) = registry.begin()?;
        let result = (|| {
            emit(&app, job_id, "preparing", true)?;
            if cancelled.load(Ordering::Acquire) {
                return Err(AppError::BackupCancelled);
            }
            emit(&app, job_id, "compressing", true)?;
            let preview = export_encrypted(
                app.state::<AppPaths>().inner(),
                &PathBuf::from(destination),
                Zeroizing::new(password),
            )?;
            if cancelled.load(Ordering::Acquire) {
                return Err(AppError::BackupCancelled);
            }
            emit(&app, job_id, "completed", false)?;
            Ok(BackupJobResult { job_id, preview })
        })();
        if result.is_err() {
            let _ = emit(&app, job_id, "failed", false);
        }
        registry.finish(job_id);
        result
    })
    .await
    .map_err(|_| CommandError::from(AppError::StateUnavailable))?
    .map_err(Into::into)
    .inspect(|_| {
        let _ = event_app.emit("backup://changed", ());
    })
}

#[tauri::command]
pub async fn preview_backup_restore(
    source: String,
    password: String,
) -> Result<BackupRestorePreview, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        preview_encrypted(&PathBuf::from(source), Zeroizing::new(password)).map(|value| value.0)
    })
    .await
    .map_err(|_| CommandError::from(AppError::StateUnavailable))?
    .map_err(Into::into)
}

#[tauri::command]
pub async fn commit_backup_restore(
    app: AppHandle,
    source: String,
    password: String,
    confirmed: bool,
) -> Result<BackupJobResult, CommandError> {
    if !confirmed {
        return Err(AppError::BackupRestoreFailed.into());
    }
    tauri::async_runtime::spawn_blocking(move || commit_from_app(&app, source, password))
        .await
        .map_err(|_| CommandError::from(AppError::StateUnavailable))?
        .map_err(Into::into)
}

fn commit_from_app(
    app: &AppHandle,
    source: String,
    password: String,
) -> Result<BackupJobResult, AppError> {
    let registry = app.state::<BackupJobRegistry>();
    let (job_id, cancelled) = registry.begin()?;
    let result = (|| {
        emit(app, job_id, "validating", true)?;
        let (preview, backup) =
            preview_encrypted(&PathBuf::from(source), Zeroizing::new(password))?;
        if cancelled.load(Ordering::Acquire) {
            return Err(AppError::BackupCancelled);
        }
        let paths = app.state::<AppPaths>();
        let secret = app.state::<ControllerSecret>();
        let mut prepared = prepare_restore(paths.inner(), backup, secret.value())?;
        for config in prepared.generated_configs()? {
            if cancelled.load(Ordering::Acquire) {
                finish_restore(prepared);
                return Err(AppError::BackupCancelled);
            }
            app.state::<std::sync::Mutex<CoreManager>>()
                .lock()
                .map_err(|_| AppError::StateUnavailable)?
                .test_config(app, &config)?;
        }

        let previous_core = app
            .state::<std::sync::Mutex<CoreManager>>()
            .lock()
            .map_err(|_| AppError::StateUnavailable)?
            .status();
        if previous_core.owner == CoreOwner::Service {
            disable_tun_for_restore(app)?;
        } else if previous_core.phase == CorePhase::Running {
            run_from_app(app, CoreOperation::Stop)?;
        }

        emit(app, job_id, "restoring", false)?;
        commit_prepared(paths.inner(), &mut prepared)?;
        let committed = reload_repositories(app)
            .and_then(|_| rebuild_active_runtime(app))
            .and_then(|_| resume_after_restore(app, &previous_core));
        if let Err(error) = committed {
            let rollback = rollback_prepared(paths.inner(), &mut prepared)
                .and_then(|_| reload_repositories(app));
            finish_restore(prepared);
            return match rollback {
                Ok(()) => Err(error),
                Err(_) => Err(AppError::BackupRestoreFailed),
            };
        }
        finish_restore(prepared);
        emit(app, job_id, "completed", false)?;
        let _ = app.emit("backup://restored", ());
        Ok(BackupJobResult { job_id, preview })
    })();
    if result.is_err() {
        let _ = emit(app, job_id, "failed", false);
    }
    registry.finish(job_id);
    result
}

fn reload_repositories(app: &AppHandle) -> Result<(), AppError> {
    let paths = app.state::<AppPaths>();
    *app.state::<std::sync::Mutex<SettingsRepository>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)? =
        SettingsRepository::load_with_profiles(paths.settings_file(), &paths.profiles_dir())?;
    *app.state::<std::sync::Mutex<NetworkSettingsRepository>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)? =
        NetworkSettingsRepository::load(paths.network_settings_file())?;
    *app.state::<std::sync::Mutex<TunSettingsRepository>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)? =
        TunSettingsRepository::load(paths.tun_settings_file())?;
    *app.state::<std::sync::Mutex<SelectionRepository>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)? =
        SelectionRepository::load(paths.proxy_selections_file())?;
    *app.state::<std::sync::Mutex<RoutingOverrideRepository>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)? =
        RoutingOverrideRepository::load(paths.routing_overrides_file())?;
    *app.state::<std::sync::Mutex<ChainRepository>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)? =
        ChainRepository::load(paths.proxy_chains_file())?;
    *app.state::<std::sync::Mutex<ProfileService>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)? = ProfileService::load(paths.profiles_dir())?;
    Ok(())
}

fn rebuild_active_runtime(app: &AppHandle) -> Result<(), AppError> {
    let paths = app.state::<AppPaths>();
    let secret = app.state::<ControllerSecret>();
    let profiles = app.state::<std::sync::Mutex<ProfileService>>();
    let profiles = profiles.lock().map_err(|_| AppError::StateUnavailable)?;
    let Some(id) = profiles.active_profile_id() else {
        let _ = std::fs::remove_file(paths.active_config_file());
        return Ok(());
    };
    let generated = profiles.generated_config_path(id)?;
    let network = app
        .state::<std::sync::Mutex<NetworkSettingsRepository>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .get();
    let tun = app
        .state::<std::sync::Mutex<TunSettingsRepository>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .get();
    let overrides = app
        .state::<std::sync::Mutex<RoutingOverrideRepository>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .get();
    let candidate = paths.runtime.join("backup-restore-candidate.yaml");
    RuntimeMaterializer::materialize_with_overrides_and_chains(
        &generated,
        &candidate,
        &network,
        &tun,
        secret.value(),
        &overrides,
        Some(id),
        &app.state::<std::sync::Mutex<crate::proxy::ChainRepository>>()
            .lock()
            .map_err(|_| AppError::StateUnavailable)?
            .definitions(),
    )?;
    app.state::<std::sync::Mutex<CoreManager>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .test_config(app, &candidate)?;
    atomic_write(&paths.active_config_file(), &std::fs::read(&candidate)?)?;
    let _ = std::fs::remove_file(candidate);
    Ok(())
}

fn resume_after_restore(app: &AppHandle, previous: &CoreStatus) -> Result<(), AppError> {
    let tun = app
        .state::<std::sync::Mutex<TunSettingsRepository>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .get();
    if tun.capture_mode == CaptureMode::Tun {
        restore_persisted_tun_from_app(app, &tun)?;
    } else if previous.owner == CoreOwner::Local && previous.phase == CorePhase::Running {
        run_from_app(app, CoreOperation::Start)?;
    }
    Ok(())
}

#[tauri::command]
pub fn cancel_backup_job(
    registry: tauri::State<'_, BackupJobRegistry>,
    job_id: Uuid,
) -> Result<(), CommandError> {
    registry.cancel(job_id).map_err(Into::into)
}

#[tauri::command]
pub fn get_webdav_settings(
    paths: tauri::State<'_, AppPaths>,
) -> Result<Option<WebDavSettings>, CommandError> {
    webdav::load(&paths.webdav_settings_file()).map_err(Into::into)
}

#[tauri::command]
pub fn save_webdav_settings(
    paths: tauri::State<'_, AppPaths>,
    settings: WebDavSettings,
    password: Option<String>,
) -> Result<WebDavSettings, CommandError> {
    webdav::save(
        &paths.webdav_settings_file(),
        settings,
        password.map(Zeroizing::new),
    )
    .map_err(Into::into)
}

fn required_webdav(paths: &AppPaths) -> Result<WebDavSettings, AppError> {
    webdav::load(&paths.webdav_settings_file())?.ok_or(AppError::BackupInvalid)
}

#[tauri::command]
pub async fn test_webdav_connection(app: AppHandle) -> Result<(), CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        webdav::test(&required_webdav(app.state::<AppPaths>().inner())?)
    })
    .await
    .map_err(|_| CommandError::from(AppError::StateUnavailable))?
    .map_err(Into::into)
}

#[tauri::command]
pub async fn list_webdav_backups(app: AppHandle) -> Result<Vec<WebDavSnapshot>, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        webdav::list(&required_webdav(app.state::<AppPaths>().inner())?)
    })
    .await
    .map_err(|_| CommandError::from(AppError::StateUnavailable))?
    .map_err(Into::into)
}

#[tauri::command]
pub async fn upload_webdav_backup(
    app: AppHandle,
    source: String,
) -> Result<WebDavSnapshot, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        webdav::upload(
            &required_webdav(app.state::<AppPaths>().inner())?,
            &PathBuf::from(source),
        )
    })
    .await
    .map_err(|_| CommandError::from(AppError::StateUnavailable))?
    .map_err(Into::into)
}

#[tauri::command]
pub async fn download_webdav_backup(
    app: AppHandle,
    name: String,
    destination: String,
) -> Result<(), CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        webdav::download(
            &required_webdav(app.state::<AppPaths>().inner())?,
            &name,
            &PathBuf::from(destination),
        )
    })
    .await
    .map_err(|_| CommandError::from(AppError::StateUnavailable))?
    .map_err(Into::into)
}

#[tauri::command]
pub async fn delete_webdav_backup(
    app: AppHandle,
    name: String,
    confirmed: bool,
) -> Result<(), CommandError> {
    if !confirmed {
        return Err(AppError::BackupRestoreFailed.into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        webdav::delete(&required_webdav(app.state::<AppPaths>().inner())?, &name)
    })
    .await
    .map_err(|_| CommandError::from(AppError::StateUnavailable))?
    .map_err(Into::into)
}

fn emit(
    app: &AppHandle,
    job_id: Uuid,
    stage: &'static str,
    cancellable: bool,
) -> Result<(), AppError> {
    app.emit(
        PROGRESS_EVENT,
        BackupProgress {
            job_id,
            stage,
            cancellable,
        },
    )
    .map_err(|_| AppError::StateUnavailable)
}
