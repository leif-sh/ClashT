use std::{path::PathBuf, str::FromStr, sync::Mutex};

use chrono::Utc;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::{
    app_update::ensure_mutations_allowed,
    core::CoreManager,
    error::{AppError, CommandError},
    monitoring::MonitoringSupervisor,
    paths::AppPaths,
    profile::{
        CompositeDefinition, CompositeMember, CompositePreview, ProfileId, ProfileRecord,
        ProfileService, ProfileSourceKind, ProfileStatus, SubscriptionUsage,
        DEFAULT_SUBSCRIPTION_USER_AGENT,
    },
    proxy::{
        cancel_speed_tests_from_app, replay_selections, DelayJobRegistry, SelectionRepository,
    },
    routing_assets::ensure_runtime_routing_assets,
    runtime::{NetworkSettingsRepository, RoutingPolicy, RuntimeCoordinator, RuntimeMaterializer},
    security::ControllerSecret,
};

const LIST_CHANGED: &str = "profile://list-changed";
const UPDATE_PROGRESS: &str = "profile://update-progress";
const ACTIVE_CHANGED: &str = "profile://active-changed";
const OPERATION_FAILED: &str = "profile://operation-failed";
const MAX_NAME_CHARS: usize = 80;
const MAX_URL_CHARS: usize = 2048;

#[derive(Clone, Debug, Serialize)]
pub struct ProfileDto {
    id: String,
    name: String,
    source_kind: ProfileSourceKind,
    status: ProfileStatus,
    created_at: String,
    updated_at: String,
    last_success_at: Option<String>,
    masked_source_url: Option<String>,
    subscription_user_agent: Option<String>,
    update_interval_minutes: Option<u32>,
    suggested_update_interval_minutes: Option<u32>,
    next_update_at: Option<String>,
    consecutive_failures: u32,
    last_error: Option<String>,
    last_error_detail: Option<String>,
    update_paused_reason: Option<String>,
    subscription_usage: SubscriptionUsage,
    config_version: u64,
    config_hash: Option<String>,
    is_active: bool,
    composite_member_count: u16,
    referenced_by_count: u16,
}

impl ProfileDto {
    pub(crate) fn from_record(record: ProfileRecord, active_id: Option<ProfileId>) -> Self {
        Self {
            id: record.id.to_string(),
            name: record.name,
            source_kind: record.source_kind,
            status: record.status,
            created_at: record.created_at.to_rfc3339(),
            updated_at: record.updated_at.to_rfc3339(),
            last_success_at: record.last_success_at.map(|value| value.to_rfc3339()),
            masked_source_url: record.masked_source_url,
            subscription_user_agent: record.subscription_user_agent,
            update_interval_minutes: record.update_interval_minutes,
            suggested_update_interval_minutes: record.suggested_update_interval_minutes,
            next_update_at: record.next_update_at.map(|value| value.to_rfc3339()),
            consecutive_failures: record.consecutive_failures,
            last_error: record.last_error,
            last_error_detail: record.last_error_detail,
            update_paused_reason: record.update_paused_reason,
            subscription_usage: record.subscription_usage,
            config_version: record.config_version,
            config_hash: record.config_hash,
            is_active: active_id == Some(record.id),
            composite_member_count: record.composite_member_count,
            referenced_by_count: record.referenced_by_count,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct CreateSubscriptionInput {
    name: String,
    source_url: String,
    user_agent: Option<String>,
    update_interval_minutes: u32,
}

#[derive(Debug, Deserialize)]
pub struct UpdateSubscriptionInput {
    id: String,
    source_url: Option<String>,
    user_agent: Option<String>,
    update_interval_minutes: u32,
}

#[derive(Debug, Deserialize)]
pub struct ImportLocalProfileInput {
    name: String,
    path: String,
}

#[derive(Debug, Deserialize)]
pub struct RenameProfileInput {
    id: String,
    name: String,
}

#[derive(Debug, Deserialize)]
pub struct CompositeMemberInput {
    profile_id: String,
    alias: String,
    enabled: bool,
    order: u16,
}

#[derive(Debug, Deserialize)]
pub struct CreateCompositeProfileInput {
    name: String,
    members: Vec<CompositeMemberInput>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateCompositeProfileInput {
    id: String,
    members: Vec<CompositeMemberInput>,
}

#[derive(Clone, Debug, Serialize)]
pub struct CompositeProfileResult {
    profile: ProfileDto,
    preview: CompositePreview,
}

#[derive(Clone, Debug, Serialize)]
pub struct CompositeHealthDto {
    profile_id: String,
    revision: u64,
    status: ProfileStatus,
    members: Vec<CompositeMemberHealthDto>,
}

#[derive(Clone, Debug, Serialize)]
pub struct CompositeMemberHealthDto {
    profile_id: String,
    alias: String,
    enabled: bool,
    order: u16,
    status: ProfileStatus,
    last_success_at: Option<String>,
    last_error: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
struct ProgressEvent {
    profile_id: String,
    stage: &'static str,
    percent: u8,
}

#[derive(Clone, Debug, Serialize)]
struct FailedEvent {
    profile_id: Option<String>,
    code: &'static str,
    message: String,
    detail: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
struct ActiveChangedEvent {
    profile_id: String,
    config_version: u64,
}

#[tauri::command(async)]
pub fn list_profiles(
    service: State<'_, Mutex<ProfileService>>,
) -> Result<Vec<ProfileDto>, CommandError> {
    let service = service.lock().map_err(|_| AppError::StateUnavailable)?;
    let active_id = service.active_profile_id();
    Ok(service
        .list()
        .into_iter()
        .map(|record| ProfileDto::from_record(record, active_id))
        .collect())
}

#[tauri::command(async)]
pub fn get_profile_detail(
    id: String,
    service: State<'_, Mutex<ProfileService>>,
) -> Result<ProfileDto, CommandError> {
    let id = parse_id(&id)?;
    let service = service.lock().map_err(|_| AppError::StateUnavailable)?;
    Ok(ProfileDto::from_record(
        service.get(id)?,
        service.active_profile_id(),
    ))
}

#[tauri::command]
pub async fn create_subscription(
    app: AppHandle,
    input: CreateSubscriptionInput,
) -> Result<ProfileDto, CommandError> {
    ensure_mutations_allowed(&app)?;
    validate_name(&input.name)?;
    validate_url(&input.source_url)?;
    let event_app = app.clone();
    let result =
        tauri::async_runtime::spawn_blocking(move || create_subscription_from_app(&app, input))
            .await
            .map_err(|_| CommandError::from(AppError::StateUnavailable))?;

    result.map_err(|(id, error)| emit_operation_failed(&event_app, id, error))
}

fn create_subscription_from_app(
    app: &AppHandle,
    input: CreateSubscriptionInput,
) -> Result<ProfileDto, (Option<ProfileId>, AppError)> {
    let mut created_id = None;
    let result = (|| {
        let profiles = app.state::<Mutex<ProfileService>>();
        let id = {
            let mut profiles = profiles.lock().map_err(|_| AppError::StateUnavailable)?;
            profiles
                .create_subscription(
                    &input.name,
                    &input.source_url,
                    input
                        .user_agent
                        .as_deref()
                        .unwrap_or(DEFAULT_SUBSCRIPTION_USER_AGENT),
                    input.update_interval_minutes,
                    Utc::now(),
                )?
                .id
        };
        created_id = Some(id);
        emit_list_changed(app)?;
        emit_progress(app, Some(id), "downloading", 15)?;

        {
            let paths = app.state::<AppPaths>();
            let secret = app.state::<ControllerSecret>();
            let mut profiles = profiles.lock().map_err(|_| AppError::StateUnavailable)?;
            profiles.refresh_and_prepare(
                app,
                id,
                &paths.runtime,
                secret.value(),
                Utc::now(),
                |stage, percent| {
                    let _ = emit_progress(app, Some(id), stage, percent);
                },
            )?;
        }
        emit_progress(app, Some(id), "saved", 80)?;

        let coordinator = app.state::<Mutex<RuntimeCoordinator>>();
        let _coordinator = coordinator.lock().map_err(|_| AppError::StateUnavailable)?;
        let network_settings = app.state::<Mutex<NetworkSettingsRepository>>();
        let selections = app.state::<Mutex<SelectionRepository>>();
        let profiles = app.state::<Mutex<ProfileService>>();
        let core = app.state::<Mutex<CoreManager>>();
        let network_settings = network_settings
            .lock()
            .map_err(|_| AppError::StateUnavailable)?;
        let mut selections = selections.lock().map_err(|_| AppError::StateUnavailable)?;
        let mut profiles = profiles.lock().map_err(|_| AppError::StateUnavailable)?;

        let (record, activated) = if should_auto_activate(profiles.active_profile_id()) {
            let mut core = core.lock().map_err(|_| AppError::StateUnavailable)?;
            let paths = app.state::<AppPaths>();
            let secret = app.state::<ControllerSecret>();
            let generated = profiles.generated_config_path(id)?;
            let candidate = paths.runtime.join("candidate-active.yaml");
            let tun_settings = app
                .state::<Mutex<crate::tun::TunSettingsRepository>>()
                .lock()
                .map_err(|_| AppError::StateUnavailable)?
                .get();
            let network_settings = network_settings.get();
            if network_settings.routing_policy == RoutingPolicy::Smart {
                ensure_runtime_routing_assets(app, &paths.runtime)?;
            }
            let routing_overrides = app
                .state::<Mutex<crate::routing_overrides::RoutingOverrideRepository>>()
                .lock()
                .map_err(|_| AppError::StateUnavailable)?
                .get();
            RuntimeMaterializer::materialize_with_overrides_and_chains(
                &generated,
                &candidate,
                &network_settings,
                &tun_settings,
                secret.value(),
                &routing_overrides,
                Some(id),
                &app.state::<Mutex<crate::proxy::ChainRepository>>()
                    .lock()
                    .map_err(|_| AppError::StateUnavailable)?
                    .definitions(),
            )?;
            core.test_config(app, &candidate)?;
            let record = profiles.switch_profile_candidate(
                id,
                &candidate,
                &paths.active_config_file(),
                &paths.previous_active_config_file(),
                &mut *core,
            )?;
            if core.is_running() {
                replay_selections(&core, &mut selections, id);
            }
            (record, true)
        } else {
            (profiles.get(id)?, false)
        };
        let active_id = profiles.active_profile_id();
        drop(profiles);
        drop(selections);
        drop(network_settings);
        drop(_coordinator);

        emit_list_changed(app)?;
        if activated {
            app.emit(
                ACTIVE_CHANGED,
                ActiveChangedEvent {
                    profile_id: id.to_string(),
                    config_version: record.config_version,
                },
            )
            .map_err(|_| AppError::StateUnavailable)?;
            emit_progress(app, Some(id), "switched", 100)?;
        } else {
            emit_progress(app, Some(id), "saved", 100)?;
        }
        Ok(ProfileDto::from_record(record, active_id))
    })();
    result.map_err(|error| (created_id, error))
}

fn should_auto_activate(active_id: Option<ProfileId>) -> bool {
    active_id.is_none()
}

#[tauri::command(async)]
pub fn update_subscription(
    app: AppHandle,
    input: UpdateSubscriptionInput,
    service: State<'_, Mutex<ProfileService>>,
) -> Result<ProfileDto, CommandError> {
    ensure_mutations_allowed(&app)?;
    if let Some(source_url) = &input.source_url {
        validate_url(source_url)?;
    }
    let id = parse_id(&input.id)?;
    let mut service = service.lock().map_err(|_| AppError::StateUnavailable)?;
    let record = service.update_subscription(
        id,
        input.source_url.as_deref(),
        input
            .user_agent
            .as_deref()
            .unwrap_or(DEFAULT_SUBSCRIPTION_USER_AGENT),
        input.update_interval_minutes,
        Utc::now(),
    )?;
    let dto = ProfileDto::from_record(record, service.active_profile_id());
    emit_list_changed(&app)?;
    Ok(dto)
}

#[tauri::command]
pub async fn import_local_profile(
    app: AppHandle,
    input: ImportLocalProfileInput,
) -> Result<ProfileDto, CommandError> {
    ensure_mutations_allowed(&app)?;
    validate_name(&input.name)?;
    let path = PathBuf::from(input.path);
    run_blocking(app, None, move |app, service| {
        emit_progress(app, None, "importing", 20)?;
        let record = service.import_local(&input.name, &path, Utc::now())?;
        let id = record.id;
        emit_progress(app, Some(id), "validating", 60)?;
        prepare(app, service, id, || {
            let _ = emit_progress(app, Some(id), "retrying_validation", 70);
        })?;
        emit_progress(app, Some(id), "saved", 100)?;
        Ok(id)
    })
    .await
}

#[tauri::command(async)]
pub fn rename_profile(
    app: AppHandle,
    input: RenameProfileInput,
    service: State<'_, Mutex<ProfileService>>,
) -> Result<ProfileDto, CommandError> {
    ensure_mutations_allowed(&app)?;
    validate_name(&input.name)?;
    let id = parse_id(&input.id)?;
    let mut service = service.lock().map_err(|_| AppError::StateUnavailable)?;
    let record = service.rename(id, &input.name, Utc::now())?;
    let dto = ProfileDto::from_record(record, service.active_profile_id());
    emit_list_changed(&app)?;
    Ok(dto)
}

#[tauri::command(async)]
pub fn preview_composite_profile(
    input: CreateCompositeProfileInput,
    service: State<'_, Mutex<ProfileService>>,
) -> Result<CompositePreview, CommandError> {
    validate_name(&input.name)?;
    let members = parse_composite_members(input.members)?;
    let service = service.lock().map_err(|_| AppError::StateUnavailable)?;
    service
        .preview_composite(members)
        .map_err(CommandError::from)
}

#[tauri::command]
pub async fn create_composite_profile(
    app: AppHandle,
    input: CreateCompositeProfileInput,
) -> Result<CompositeProfileResult, CommandError> {
    ensure_mutations_allowed(&app)?;
    validate_name(&input.name)?;
    let members = parse_composite_members(input.members)?;
    let event_app = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let paths = app.state::<AppPaths>();
        let secret = app.state::<ControllerSecret>();
        let coordinator = app.state::<Mutex<RuntimeCoordinator>>();
        let _coordinator = coordinator.lock().map_err(|_| AppError::StateUnavailable)?;
        let profiles = app.state::<Mutex<ProfileService>>();
        let mut profiles = profiles.lock().map_err(|_| AppError::StateUnavailable)?;
        let (record, preview) = profiles.create_composite(
            &app,
            &input.name,
            members,
            &paths.runtime,
            secret.value(),
            Utc::now(),
        )?;
        let dto = ProfileDto::from_record(record, profiles.active_profile_id());
        drop(profiles);
        emit_list_changed(&app)?;
        Ok::<_, AppError>(CompositeProfileResult {
            profile: dto,
            preview,
        })
    })
    .await
    .map_err(|_| CommandError::from(AppError::StateUnavailable))?;
    result.map_err(|error| emit_operation_failed(&event_app, None, error))
}

#[tauri::command]
pub async fn update_composite_profile(
    app: AppHandle,
    input: UpdateCompositeProfileInput,
) -> Result<CompositeProfileResult, CommandError> {
    ensure_mutations_allowed(&app)?;
    let id = parse_id(&input.id)?;
    let members = parse_composite_members(input.members)?;
    mutate_composite(app, id, move |app, profiles| {
        let paths = app.state::<AppPaths>();
        let secret = app.state::<ControllerSecret>();
        profiles.update_composite(app, id, members, &paths.runtime, secret.value(), Utc::now())
    })
    .await
}

#[tauri::command]
pub async fn refresh_composite_profile(
    app: AppHandle,
    id: String,
) -> Result<CompositeProfileResult, CommandError> {
    ensure_mutations_allowed(&app)?;
    let id = parse_id(&id)?;
    let progress_app = app.clone();
    mutate_composite(app, id, move |app, profiles| {
        let paths = app.state::<AppPaths>();
        let secret = app.state::<ControllerSecret>();
        profiles.refresh_composite(
            app,
            id,
            &paths.runtime,
            secret.value(),
            Utc::now(),
            |stage, percent| {
                let _ = emit_progress(&progress_app, Some(id), stage, percent);
            },
        )
    })
    .await
}

#[tauri::command(async)]
pub fn get_composite_health(
    id: String,
    service: State<'_, Mutex<ProfileService>>,
) -> Result<CompositeHealthDto, CommandError> {
    let id = parse_id(&id)?;
    let service = service.lock().map_err(|_| AppError::StateUnavailable)?;
    let record = service.get(id)?;
    let definition = service.composite_definition(id)?;
    composite_health(&service, record.status, definition).map_err(CommandError::from)
}

async fn mutate_composite<F>(
    app: AppHandle,
    id: ProfileId,
    operation: F,
) -> Result<CompositeProfileResult, CommandError>
where
    F: FnOnce(
            &AppHandle,
            &mut ProfileService,
        ) -> Result<(ProfileRecord, CompositePreview), AppError>
        + Send
        + 'static,
{
    let event_app = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let coordinator = app.state::<Mutex<RuntimeCoordinator>>();
        let _coordinator = coordinator.lock().map_err(|_| AppError::StateUnavailable)?;
        let profiles = app.state::<Mutex<ProfileService>>();
        let mut profiles = profiles.lock().map_err(|_| AppError::StateUnavailable)?;
        let (record, preview) = operation(&app, &mut profiles)?;
        if profiles.active_profile_id() == Some(id) {
            if let Err(error) = apply_composite_runtime(&app, &mut profiles, id) {
                profiles
                    .restore_previous_composite(id, Utc::now())
                    .map_err(|_| AppError::ProfileRollbackFailed)?;
                return Err(error);
            }
        }
        let dto = ProfileDto::from_record(record, profiles.active_profile_id());
        drop(profiles);
        emit_progress(&app, Some(id), "saved", 100)?;
        emit_list_changed(&app)?;
        Ok::<_, AppError>(CompositeProfileResult {
            profile: dto,
            preview,
        })
    })
    .await
    .map_err(|_| CommandError::from(AppError::StateUnavailable))?;
    result.map_err(|error| emit_operation_failed(&event_app, Some(id), error))
}

fn apply_composite_runtime(
    app: &AppHandle,
    profiles: &mut ProfileService,
    id: ProfileId,
) -> Result<(), AppError> {
    let paths = app.state::<AppPaths>();
    let network_settings = app
        .state::<Mutex<NetworkSettingsRepository>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .get();
    let tun_settings = app
        .state::<Mutex<crate::tun::TunSettingsRepository>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .get();
    if network_settings.routing_policy == RoutingPolicy::Smart {
        ensure_runtime_routing_assets(app, &paths.runtime)?;
    }
    let overrides = app
        .state::<Mutex<crate::routing_overrides::RoutingOverrideRepository>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .get();
    let secret = app.state::<ControllerSecret>();
    let generated = profiles.generated_config_path(id)?;
    let candidate = paths.runtime.join("candidate-active.yaml");
    RuntimeMaterializer::materialize_with_overrides_and_chains(
        &generated,
        &candidate,
        &network_settings,
        &tun_settings,
        secret.value(),
        &overrides,
        Some(id),
        &app.state::<Mutex<crate::proxy::ChainRepository>>()
            .lock()
            .map_err(|_| AppError::StateUnavailable)?
            .definitions(),
    )?;
    let core = app.state::<Mutex<CoreManager>>();
    let mut core = core.lock().map_err(|_| AppError::StateUnavailable)?;
    core.test_config(app, &candidate)?;
    profiles.apply_active_runtime_candidate(
        id,
        &candidate,
        &paths.active_config_file(),
        &paths.previous_active_config_file(),
        &mut *core,
        || Ok(()),
    )?;
    Ok(())
}

fn parse_composite_members(
    members: Vec<CompositeMemberInput>,
) -> Result<Vec<CompositeMember>, CommandError> {
    members
        .into_iter()
        .map(|member| {
            Ok(CompositeMember {
                profile_id: parse_id(&member.profile_id)?,
                alias: member.alias,
                enabled: member.enabled,
                order: member.order,
            })
        })
        .collect()
}

fn composite_health(
    service: &ProfileService,
    status: ProfileStatus,
    definition: CompositeDefinition,
) -> Result<CompositeHealthDto, AppError> {
    let mut members = Vec::with_capacity(definition.members.len());
    for member in definition.members {
        let profile = service.get(member.profile_id)?;
        members.push(CompositeMemberHealthDto {
            profile_id: member.profile_id.to_string(),
            alias: member.alias,
            enabled: member.enabled,
            order: member.order,
            status: profile.status,
            last_success_at: profile.last_success_at.map(|value| value.to_rfc3339()),
            last_error: profile.last_error,
        });
    }
    Ok(CompositeHealthDto {
        profile_id: definition.profile_id.to_string(),
        revision: definition.revision,
        status,
        members,
    })
}

#[tauri::command(async)]
pub fn delete_profile(
    app: AppHandle,
    id: String,
    service: State<'_, Mutex<ProfileService>>,
    selections: State<'_, Mutex<SelectionRepository>>,
) -> Result<(), CommandError> {
    ensure_mutations_allowed(&app)?;
    let id = parse_id(&id)?;
    let delay_jobs = app.state::<Mutex<DelayJobRegistry>>();
    let mut delay_jobs = delay_jobs.lock().map_err(|_| AppError::StateUnavailable)?;
    delay_jobs.cancel_profile(id);
    cancel_speed_tests_from_app(&app)?;
    let mut selections = selections.lock().map_err(|_| AppError::StateUnavailable)?;
    let mut service = service.lock().map_err(|_| AppError::StateUnavailable)?;
    drop(delay_jobs);
    service.delete(id)?;
    selections.remove_profile(id)?;
    app.state::<Mutex<crate::proxy::ChainRepository>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .remove_profile(id)?;
    emit_list_changed(&app)?;
    Ok(())
}

#[tauri::command]
pub async fn refresh_profile(app: AppHandle, id: String) -> Result<ProfileDto, CommandError> {
    ensure_mutations_allowed(&app)?;
    let id = parse_id(&id)?;
    run_blocking(app, Some(id), move |app, service| {
        emit_progress(app, Some(id), "downloading", 15)?;
        let paths = app.state::<AppPaths>();
        let secret = app.state::<ControllerSecret>();
        service.refresh_and_prepare(
            app,
            id,
            &paths.runtime,
            secret.value(),
            Utc::now(),
            |stage, percent| {
                let _ = emit_progress(app, Some(id), stage, percent);
            },
        )?;
        emit_progress(app, Some(id), "saved", 100)?;
        Ok(id)
    })
    .await
}

#[tauri::command]
pub async fn switch_profile(app: AppHandle, id: String) -> Result<ProfileDto, CommandError> {
    ensure_mutations_allowed(&app)?;
    let id = parse_id(&id)?;
    let event_app = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let coordinator = app.state::<Mutex<RuntimeCoordinator>>();
        let _coordinator = coordinator.lock().map_err(|_| AppError::StateUnavailable)?;
        let paths = app.state::<AppPaths>();
        let delay_jobs = app.state::<Mutex<DelayJobRegistry>>();
        let profiles = app.state::<Mutex<ProfileService>>();
        let network_settings = app.state::<Mutex<NetworkSettingsRepository>>();
        let selections = app.state::<Mutex<SelectionRepository>>();
        let core = app.state::<Mutex<CoreManager>>();
        let result = {
            let mut delay_jobs = delay_jobs.lock().map_err(|_| AppError::StateUnavailable)?;
            delay_jobs.cancel_all();
            cancel_speed_tests_from_app(&app)?;
            let network_settings = network_settings
                .lock()
                .map_err(|_| AppError::StateUnavailable)?;
            let mut selections = selections.lock().map_err(|_| AppError::StateUnavailable)?;
            let mut profiles = profiles.lock().map_err(|_| AppError::StateUnavailable)?;
            drop(delay_jobs);
            let mut core = core.lock().map_err(|_| AppError::StateUnavailable)?;
            let generated = profiles.generated_config_path(id)?;
            let candidate = paths.runtime.join("candidate-active.yaml");
            let secret = app.state::<ControllerSecret>();
            let tun_settings = app
                .state::<Mutex<crate::tun::TunSettingsRepository>>()
                .lock()
                .map_err(|_| AppError::StateUnavailable)?
                .get();
            let network_settings = network_settings.get();
            if network_settings.routing_policy == RoutingPolicy::Smart {
                ensure_runtime_routing_assets(&app, &paths.runtime)?;
            }
            let routing_overrides = app
                .state::<Mutex<crate::routing_overrides::RoutingOverrideRepository>>()
                .lock()
                .map_err(|_| AppError::StateUnavailable)?
                .get();
            RuntimeMaterializer::materialize_with_overrides_and_chains(
                &generated,
                &candidate,
                &network_settings,
                &tun_settings,
                secret.value(),
                &routing_overrides,
                Some(id),
                &app.state::<Mutex<crate::proxy::ChainRepository>>()
                    .lock()
                    .map_err(|_| AppError::StateUnavailable)?
                    .definitions(),
            )?;
            core.test_config(&app, &candidate)?;
            let result = profiles.switch_profile_candidate(
                id,
                &candidate,
                &paths.active_config_file(),
                &paths.previous_active_config_file(),
                &mut *core,
            );
            if result.is_ok() && core.is_running() {
                replay_selections(&core, &mut selections, id);
            }
            if matches!(result, Err(AppError::ProfileRollbackFailed)) {
                let _ = app.emit("core://status-changed", core.status());
            }
            result.map(|record| ProfileDto::from_record(record, Some(id)))
        }?;
        emit_list_changed(&app)?;
        app.emit(
            ACTIVE_CHANGED,
            ActiveChangedEvent {
                profile_id: result.id.clone(),
                config_version: result.config_version,
            },
        )
        .map_err(|_| AppError::StateUnavailable)?;
        if let Ok(core) = app.state::<Mutex<CoreManager>>().lock() {
            if let Ok(adapter) = core.monitoring_adapter() {
                let monitoring = app.state::<MonitoringSupervisor>();
                monitoring.mark_unavailable(&app);
                monitoring.resume(app.clone(), adapter)?;
            }
        }
        Ok::<_, AppError>(result)
    })
    .await
    .map_err(|_| CommandError::from(AppError::StateUnavailable))?;

    result.map_err(|error| emit_operation_failed(&event_app, Some(id), error))
}

async fn run_blocking<F>(
    app: AppHandle,
    event_id: Option<ProfileId>,
    operation: F,
) -> Result<ProfileDto, CommandError>
where
    F: FnOnce(&AppHandle, &mut ProfileService) -> Result<ProfileId, AppError> + Send + 'static,
{
    let event_app = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Mutex<ProfileService>>();
        let mut service = state.lock().map_err(|_| AppError::StateUnavailable)?;
        let id = operation(&app, &mut service)?;
        let dto = ProfileDto::from_record(service.get(id)?, service.active_profile_id());
        emit_list_changed(&app)?;
        Ok::<_, AppError>(dto)
    })
    .await
    .map_err(|_| CommandError::from(AppError::StateUnavailable))?;

    result.map_err(|error| emit_operation_failed(&event_app, event_id, error))
}

fn emit_operation_failed(app: &AppHandle, id: Option<ProfileId>, error: AppError) -> CommandError {
    let command_error = CommandError::from(error);
    let _ = app.emit(
        OPERATION_FAILED,
        FailedEvent {
            profile_id: id.map(|value| value.to_string()),
            code: command_error.code,
            message: command_error.message.clone(),
            detail: command_error.detail.clone(),
        },
    );
    command_error
}

fn prepare<F>(
    app: &AppHandle,
    service: &mut ProfileService,
    id: ProfileId,
    on_validation_retry: F,
) -> Result<(), AppError>
where
    F: FnOnce(),
{
    let paths = app.state::<AppPaths>();
    let secret = app.state::<ControllerSecret>();
    service.prepare_candidate(
        app,
        id,
        &paths.runtime,
        secret.value(),
        Utc::now(),
        on_validation_retry,
    )?;
    Ok(())
}

fn parse_id(value: &str) -> Result<ProfileId, AppError> {
    ProfileId::from_str(value).map_err(|_| AppError::ProfileNotFound)
}

fn validate_name(value: &str) -> Result<(), AppError> {
    let count = value.trim().chars().count();
    if count == 0 || count > MAX_NAME_CHARS {
        return Err(AppError::InvalidProfileName);
    }
    Ok(())
}

fn validate_url(value: &str) -> Result<(), AppError> {
    if value.chars().count() > MAX_URL_CHARS {
        return Err(AppError::InvalidSubscriptionUrl);
    }
    Ok(())
}

fn emit_progress(
    app: &AppHandle,
    id: Option<ProfileId>,
    stage: &'static str,
    percent: u8,
) -> Result<(), AppError> {
    app.emit(
        UPDATE_PROGRESS,
        ProgressEvent {
            profile_id: id.map(|value| value.to_string()).unwrap_or_default(),
            stage,
            percent,
        },
    )
    .map_err(|_| AppError::StateUnavailable)
}

pub(crate) fn emit_list_changed(app: &AppHandle) -> Result<(), AppError> {
    app.emit(LIST_CHANGED, ())
        .map_err(|_| AppError::StateUnavailable)
}

#[cfg(test)]
mod tests {
    use super::{should_auto_activate, validate_name, validate_url, ProfileDto};
    use crate::profile::{ProfileId, ProfileRecord};
    use chrono::{TimeZone, Utc};

    #[test]
    fn command_boundaries_reject_oversized_values() {
        assert!(validate_name(&"n".repeat(81)).is_err());
        assert!(validate_url(&"u".repeat(2049)).is_err());
    }

    #[test]
    fn public_dto_does_not_serialize_private_fields() {
        let record = ProfileRecord::subscription(
            "Private".to_string(),
            "https://example.com/…".to_string(),
            60,
            Utc.with_ymd_and_hms(2026, 6, 14, 1, 0, 0).unwrap(),
        );
        let value = serde_json::to_value(ProfileDto::from_record(record, None)).unwrap();
        assert!(value.get("source_url").is_none());
        assert!(value.get("yaml").is_none());
        assert_eq!(value["masked_source_url"], "https://example.com/…");
    }

    #[test]
    fn only_the_first_valid_subscription_is_automatically_activated() {
        assert!(should_auto_activate(None));
        assert!(!should_auto_activate(Some(ProfileId::new())));
    }
}
