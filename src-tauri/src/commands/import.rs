use std::{fs, path::PathBuf, sync::Mutex};

use chrono::Utc;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};
use uuid::Uuid;

use crate::{
    app_update::ensure_mutations_allowed,
    commands::profile::{emit_list_changed, ProfileDto},
    core::CoreManager,
    error::{AppError, CommandError},
    paths::AppPaths,
    profile::{
        candidate_from_text, fill_downloaded_source, parse_deep_link, set_clash_scheme,
        url_scheme_status, ConfigGenerator, DuplicateSummaryDto, ImportCandidate, ImportPreviewDto,
        ImportPreviewRegistry, ImportSourceKind, ProfileService, UrlSchemeStatus,
    },
    security::ControllerSecret,
};

const MAX_NAME_CHARS: usize = 80;

#[derive(Debug, Deserialize)]
pub struct PreviewImportTextInput {
    text: String,
    source_kind: ImportSourceKind,
    suggested_name: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct PreviewImportFileInput {
    path: String,
    suggested_name: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct CommitImportInput {
    preview_id: Uuid,
    name: String,
    confirmed: bool,
    allow_duplicate: bool,
}

#[derive(Debug, Deserialize)]
pub struct SetClashSchemeInput {
    enabled: bool,
    confirmed: bool,
}

#[derive(Clone, Debug, Serialize)]
struct ImportReadyEvent {
    preview_id: Uuid,
}

#[derive(Clone, Debug, Serialize)]
struct ImportFailedEvent {
    code: &'static str,
    message: String,
}

#[tauri::command]
pub async fn preview_import_text(
    app: AppHandle,
    input: PreviewImportTextInput,
) -> Result<ImportPreviewDto, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let candidate = if matches!(input.source_kind, ImportSourceKind::DeepLink) {
            parse_deep_link(&input.text)?.0
        } else {
            candidate_from_text(
                &input.text,
                input.source_kind,
                input.suggested_name.as_deref(),
            )?
        };
        preview_candidate_from_app(&app, candidate)
    })
    .await
    .map_err(|_| CommandError::from(AppError::StateUnavailable))?
    .map_err(CommandError::from)
}

#[tauri::command]
pub async fn preview_import_file(
    app: AppHandle,
    input: PreviewImportFileInput,
) -> Result<ImportPreviewDto, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let bytes = app
            .state::<Mutex<ProfileService>>()
            .lock()
            .map_err(|_| AppError::StateUnavailable)?
            .read_import_file(&PathBuf::from(input.path))?;
        let text = std::str::from_utf8(&bytes).map_err(|_| AppError::ImportFormatUnsupported)?;
        let candidate = candidate_from_text(
            text,
            ImportSourceKind::LocalFile,
            input.suggested_name.as_deref(),
        )?;
        preview_candidate_from_app(&app, candidate)
    })
    .await
    .map_err(|_| CommandError::from(AppError::StateUnavailable))?
    .map_err(CommandError::from)
}

#[tauri::command]
pub fn get_import_preview(
    preview_id: Uuid,
    previews: State<'_, Mutex<ImportPreviewRegistry>>,
) -> Result<ImportPreviewDto, CommandError> {
    previews
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .get(preview_id, Utc::now())
        .map_err(CommandError::from)
}

#[tauri::command]
pub async fn commit_import(
    app: AppHandle,
    input: CommitImportInput,
) -> Result<ProfileDto, CommandError> {
    ensure_mutations_allowed(&app)?;
    validate_name(&input.name)?;
    if !input.confirmed {
        return Err(AppError::ImportCandidateRejected.into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let (preview, candidate) = app
            .state::<Mutex<ImportPreviewRegistry>>()
            .lock()
            .map_err(|_| AppError::StateUnavailable)?
            .consume(input.preview_id, Utc::now())?;
        if preview.duplicate.is_some() && !input.allow_duplicate {
            return Err(AppError::ImportDuplicate);
        }
        let paths = app.state::<AppPaths>();
        let secret = app.state::<ControllerSecret>();
        let profile_state = app.state::<Mutex<ProfileService>>();
        let mut profiles = profile_state
            .lock()
            .map_err(|_| AppError::StateUnavailable)?;
        let record = profiles.commit_import_candidate(
            &app,
            candidate,
            input.name.trim(),
            &paths.runtime,
            secret.value(),
            Utc::now(),
        )?;
        let dto = ProfileDto::from_record(record, profiles.active_profile_id());
        drop(profiles);
        emit_list_changed(&app)?;
        Ok(dto)
    })
    .await
    .map_err(|_| CommandError::from(AppError::StateUnavailable))?
    .map_err(CommandError::from)
}

#[tauri::command]
pub fn discard_import_preview(
    preview_id: Uuid,
    previews: State<'_, Mutex<ImportPreviewRegistry>>,
) -> Result<(), CommandError> {
    previews
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .discard(preview_id);
    Ok(())
}

#[tauri::command]
pub fn get_url_scheme_status() -> Result<UrlSchemeStatus, CommandError> {
    let executable =
        std::env::current_exe().map_err(|error| AppError::PathUnavailable(error.to_string()))?;
    url_scheme_status(&executable).map_err(CommandError::from)
}

#[tauri::command]
pub fn set_clash_scheme_ownership(
    app: AppHandle,
    input: SetClashSchemeInput,
) -> Result<UrlSchemeStatus, CommandError> {
    ensure_mutations_allowed(&app)?;
    let executable =
        std::env::current_exe().map_err(|error| AppError::PathUnavailable(error.to_string()))?;
    set_clash_scheme(&executable, input.enabled, input.confirmed)?;
    url_scheme_status(&executable).map_err(CommandError::from)
}

pub(crate) fn handle_deep_link_args(app: &AppHandle, args: Vec<String>) {
    for deep_link in args
        .into_iter()
        .filter(|value| value.starts_with("clasht://") || value.starts_with("clash://"))
        .take(8)
    {
        let app = app.clone();
        tauri::async_runtime::spawn_blocking(move || {
            match preview_deep_link_from_app(&app, &deep_link) {
                Ok(preview) => {
                    let _ = app.emit(
                        "import://preview-ready",
                        ImportReadyEvent {
                            preview_id: preview.preview_id,
                        },
                    );
                }
                Err(error) => {
                    let error = CommandError::from(error);
                    let _ = app.emit(
                        "import://preview-failed",
                        ImportFailedEvent {
                            code: error.code,
                            message: error.message,
                        },
                    );
                }
            }
        });
    }
}

pub(crate) fn preview_deep_link_from_app(
    app: &AppHandle,
    deep_link: &str,
) -> Result<ImportPreviewDto, AppError> {
    let candidate = parse_deep_link(deep_link)?.0;
    preview_candidate_from_app(app, candidate)
}

fn preview_candidate_from_app(
    app: &AppHandle,
    mut candidate: ImportCandidate,
) -> Result<ImportPreviewDto, AppError> {
    let paths = app.state::<AppPaths>();
    let profiles = app.state::<Mutex<ProfileService>>();
    if candidate.source.is_empty() {
        let source_url = candidate
            .source_url
            .as_deref()
            .ok_or(AppError::ImportInputInvalid)?;
        let source = profiles
            .lock()
            .map_err(|_| AppError::StateUnavailable)?
            .download_import_source(source_url, &paths.runtime)?;
        fill_downloaded_source(&mut candidate, source)?;
    }

    let generated =
        ConfigGenerator::generate(&candidate.source, app.state::<ControllerSecret>().value())?;
    let candidate_path = paths
        .runtime
        .join(format!("import-preview-{}.yaml", Uuid::new_v4()));
    crate::profile::storage::atomic_write(&candidate_path, &generated.bytes)?;
    let check = app
        .state::<Mutex<CoreManager>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .test_config(app, &candidate_path);
    let _ = fs::remove_file(&candidate_path);
    check.map_err(|_| AppError::ImportCandidateRejected)?;

    let profiles = profiles.lock().map_err(|_| AppError::StateUnavailable)?;
    let duplicate = profiles
        .duplicate_by_config_hash(&generated.hash)
        .map(|profile| DuplicateSummaryDto {
            profile_id: profile.id.to_string(),
            profile_name: profile.name,
        });
    let suggested_name = profiles.suggest_unique_name(&candidate.suggested_name);
    drop(profiles);
    Ok(app
        .state::<Mutex<ImportPreviewRegistry>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .insert(candidate, duplicate, suggested_name, Utc::now()))
}

fn validate_name(value: &str) -> Result<(), AppError> {
    let count = value.trim().chars().count();
    if count == 0 || count > MAX_NAME_CHARS || value.chars().any(char::is_control) {
        return Err(AppError::InvalidProfileName);
    }
    Ok(())
}
