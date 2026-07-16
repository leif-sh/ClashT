use std::{str::FromStr, sync::Mutex};

use chrono::Utc;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use crate::{
    core::CoreManager,
    error::{AppError, CommandError},
    profile::{ProfileId, ProfileService},
    proxy::{CatalogSource, OfflineCatalog, ProxyCatalog, SelectionRepository},
};

const CATALOG_CHANGED: &str = "proxy://catalog-changed";
const SELECTION_CHANGED: &str = "proxy://selection-changed";
const MAX_IDENTIFIER_CHARS: usize = 255;

#[derive(Debug, Deserialize)]
pub struct SelectProxyInput {
    profile_id: String,
    group: String,
    node: String,
}

#[derive(Debug, Serialize)]
pub struct SelectionResult {
    pending_apply: bool,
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
    use super::validate_identifier;

    #[test]
    fn rejects_empty_oversized_and_control_character_identifiers() {
        assert!(validate_identifier("").is_err());
        assert!(validate_identifier(&"x".repeat(256)).is_err());
        assert!(validate_identifier("node\nname").is_err());
        assert!(validate_identifier("正常节点").is_ok());
    }
}
