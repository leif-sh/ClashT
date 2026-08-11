use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use uuid::Uuid;

use crate::{
    app_update::ensure_mutations_allowed,
    core::CoreManager,
    error::{AppError, CommandError},
    paths::AppPaths,
    profile::ProfileService,
    proxy::{
        chain_candidates, validate_definition, ChainCandidate, ChainDefinition, ChainRepository,
    },
    routing_overrides::RoutingOverrideRepository,
    runtime::{NetworkSettingsRepository, RuntimeCoordinator, RuntimeMaterializer},
    security::ControllerSecret,
    tun::TunSettingsRepository,
};

const CHAIN_CHANGED: &str = "proxy://chain-changed";
const CATALOG_CHANGED: &str = "proxy://catalog-changed";

#[derive(Debug, Serialize)]
pub(crate) struct ChainDefinitionsDto {
    revision: u64,
    definitions: Vec<ChainDefinition>,
    candidates: Vec<ChainCandidate>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ValidateChainInput {
    definition: ChainDefinition,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ApplyChainInput {
    expected_revision: u64,
    definition: ChainDefinition,
}

#[derive(Debug, Deserialize)]
pub(crate) struct DisableChainInput {
    expected_revision: u64,
    id: Uuid,
}

#[derive(Debug, Serialize)]
pub(crate) struct ChainValidationDto {
    valid: bool,
    managed_group: Option<String>,
    warnings: Vec<&'static str>,
}

#[tauri::command]
pub(crate) async fn get_chain_definitions(
    app: AppHandle,
) -> Result<ChainDefinitionsDto, CommandError> {
    tauri::async_runtime::spawn_blocking(move || chain_definitions_from_app(&app))
        .await
        .map_err(|_| CommandError::from(AppError::StateUnavailable))?
        .map_err(Into::into)
}

#[tauri::command]
pub(crate) async fn validate_chain_definition(
    app: AppHandle,
    input: ValidateChainInput,
) -> Result<ChainValidationDto, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        prepare_chain_candidate(&app, input.definition, "candidate-chain-preview.yaml").map(
            |managed_group| ChainValidationDto {
                valid: true,
                managed_group,
                warnings: Vec::new(),
            },
        )
    })
    .await
    .map_err(|_| CommandError::from(AppError::StateUnavailable))?
    .map_err(Into::into)
}

#[tauri::command]
pub(crate) async fn apply_chain_definition(
    app: AppHandle,
    input: ApplyChainInput,
) -> Result<ChainDefinitionsDto, CommandError> {
    ensure_mutations_allowed(&app)?;
    let event_app = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || apply_chain(&app, input))
        .await
        .map_err(|_| CommandError::from(AppError::StateUnavailable))??;
    event_app
        .emit(CHAIN_CHANGED, ())
        .and_then(|_| event_app.emit(CATALOG_CHANGED, ()))
        .map_err(|_| AppError::StateUnavailable)?;
    Ok(result)
}

#[tauri::command]
pub(crate) async fn disable_chain_definition(
    app: AppHandle,
    input: DisableChainInput,
) -> Result<ChainDefinitionsDto, CommandError> {
    ensure_mutations_allowed(&app)?;
    let event_app = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || disable_chain(&app, input))
        .await
        .map_err(|_| CommandError::from(AppError::StateUnavailable))??;
    event_app
        .emit(CHAIN_CHANGED, ())
        .and_then(|_| event_app.emit(CATALOG_CHANGED, ()))
        .map_err(|_| AppError::StateUnavailable)?;
    Ok(result)
}

fn apply_chain(app: &AppHandle, input: ApplyChainInput) -> Result<ChainDefinitionsDto, AppError> {
    validate_definition(&input.definition)?;
    let coordinator = app.state::<Mutex<RuntimeCoordinator>>();
    let _coordinator = coordinator.lock().map_err(|_| AppError::StateUnavailable)?;
    let current = app
        .state::<Mutex<ChainRepository>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .definitions();
    let mut requested = current;
    if let Some(existing) = requested
        .iter_mut()
        .find(|existing| existing.id == input.definition.id)
    {
        *existing = input.definition.clone();
    } else {
        requested.push(input.definition.clone());
    }
    let (profile_id, generated, candidate) = runtime_inputs(app, "candidate-chain.yaml")?;
    if profile_id != input.definition.profile_id {
        return Err(AppError::ChainProxyMissing);
    }
    materialize(app, profile_id, &generated, &candidate, &requested)?;
    let core_state = app.state::<Mutex<CoreManager>>();
    let mut core = core_state.lock().map_err(|_| AppError::StateUnavailable)?;
    core.test_config(app, &candidate)
        .map_err(|_| AppError::ChainCandidateRejected)?;
    let paths = app.state::<AppPaths>();
    let profiles_state = app.state::<Mutex<ProfileService>>();
    let mut profiles = profiles_state
        .lock()
        .map_err(|_| AppError::StateUnavailable)?;
    let expected_revision = input.expected_revision;
    let definition = input.definition;
    profiles
        .apply_active_runtime_candidate(
            profile_id,
            &candidate,
            &paths.active_config_file(),
            &paths.previous_active_config_file(),
            &mut *core,
            || {
                app.state::<Mutex<ChainRepository>>()
                    .lock()
                    .map_err(|_| AppError::StateUnavailable)?
                    .update(expected_revision, definition)
                    .map(|_| ())
            },
        )
        .map_err(|error| match error {
            AppError::ProfileRollbackFailed => AppError::ChainCandidateRejected,
            other => other,
        })?;
    drop(profiles);
    drop(core);
    chain_definitions_from_app(app)
}

fn disable_chain(
    app: &AppHandle,
    input: DisableChainInput,
) -> Result<ChainDefinitionsDto, AppError> {
    let coordinator = app.state::<Mutex<RuntimeCoordinator>>();
    let _coordinator = coordinator.lock().map_err(|_| AppError::StateUnavailable)?;
    let repository = app.state::<Mutex<ChainRepository>>();
    let definitions = repository
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .definitions();
    let mut disabled = definitions
        .iter()
        .find(|definition| definition.id == input.id)
        .cloned()
        .ok_or(AppError::ChainInvalid)?;
    disabled.enabled = false;
    disabled.revision = disabled.revision.saturating_add(1);
    let requested = definitions
        .into_iter()
        .map(|definition| {
            if definition.id == input.id {
                disabled.clone()
            } else {
                definition
            }
        })
        .collect::<Vec<_>>();
    let (profile_id, generated, candidate) = runtime_inputs(app, "candidate-chain-disable.yaml")?;
    materialize(app, profile_id, &generated, &candidate, &requested)?;
    let core_state = app.state::<Mutex<CoreManager>>();
    let mut core = core_state.lock().map_err(|_| AppError::StateUnavailable)?;
    core.test_config(app, &candidate)
        .map_err(|_| AppError::ChainCandidateRejected)?;
    let paths = app.state::<AppPaths>();
    let profiles_state = app.state::<Mutex<ProfileService>>();
    let mut profiles = profiles_state
        .lock()
        .map_err(|_| AppError::StateUnavailable)?;
    profiles.apply_active_runtime_candidate(
        profile_id,
        &candidate,
        &paths.active_config_file(),
        &paths.previous_active_config_file(),
        &mut *core,
        || {
            app.state::<Mutex<ChainRepository>>()
                .lock()
                .map_err(|_| AppError::StateUnavailable)?
                .disable(input.expected_revision, input.id)
                .map(|_| ())
        },
    )?;
    drop(profiles);
    drop(core);
    chain_definitions_from_app(app)
}

fn prepare_chain_candidate(
    app: &AppHandle,
    definition: ChainDefinition,
    candidate_name: &str,
) -> Result<Option<String>, AppError> {
    validate_definition(&definition)?;
    let (profile_id, generated, candidate) = runtime_inputs(app, candidate_name)?;
    if definition.profile_id != profile_id {
        return Err(AppError::ChainProxyMissing);
    }
    let mut definitions = app
        .state::<Mutex<ChainRepository>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .definitions();
    definitions.retain(|existing| existing.id != definition.id);
    definitions.push(definition.clone());
    materialize(app, profile_id, &generated, &candidate, &definitions)?;
    app.state::<Mutex<CoreManager>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .test_config(app, &candidate)
        .map_err(|_| AppError::ChainCandidateRejected)?;
    Ok(definition
        .enabled
        .then(|| format!("__clasht_chain_{}", definition.id.simple())))
}

fn runtime_inputs(
    app: &AppHandle,
    candidate_name: &str,
) -> Result<
    (
        crate::profile::ProfileId,
        std::path::PathBuf,
        std::path::PathBuf,
    ),
    AppError,
> {
    let profiles = app.state::<Mutex<ProfileService>>();
    let profiles = profiles.lock().map_err(|_| AppError::StateUnavailable)?;
    let profile_id = profiles
        .active_profile_id()
        .ok_or(AppError::ProfileRequired)?;
    let generated = profiles.generated_config_path(profile_id)?;
    let candidate = app.state::<AppPaths>().runtime.join(candidate_name);
    Ok((profile_id, generated, candidate))
}

fn materialize(
    app: &AppHandle,
    profile_id: crate::profile::ProfileId,
    generated: &std::path::Path,
    candidate: &std::path::Path,
    definitions: &[ChainDefinition],
) -> Result<(), AppError> {
    let settings = app
        .state::<Mutex<NetworkSettingsRepository>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .get();
    let tun = app
        .state::<Mutex<TunSettingsRepository>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .get();
    let overrides = app
        .state::<Mutex<RoutingOverrideRepository>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .get();
    RuntimeMaterializer::materialize_with_overrides_and_chains(
        generated,
        candidate,
        &settings,
        &tun,
        app.state::<ControllerSecret>().value(),
        &overrides,
        Some(profile_id),
        definitions,
    )
}

fn chain_definitions_from_app(app: &AppHandle) -> Result<ChainDefinitionsDto, AppError> {
    let profiles = app.state::<Mutex<ProfileService>>();
    let profiles = profiles.lock().map_err(|_| AppError::StateUnavailable)?;
    let profile_id = profiles
        .active_profile_id()
        .ok_or(AppError::ProfileRequired)?;
    let generated = profiles.generated_config_path(profile_id)?;
    let repository = app.state::<Mutex<ChainRepository>>();
    let repository = repository.lock().map_err(|_| AppError::StateUnavailable)?;
    Ok(ChainDefinitionsDto {
        revision: repository.revision(),
        definitions: repository.for_profile(profile_id),
        candidates: chain_candidates(profile_id, &generated)?,
    })
}
