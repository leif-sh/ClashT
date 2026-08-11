use std::{
    collections::HashSet,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

use chrono::{DateTime, Utc};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::{
    core::CoreManager,
    error::{AppError, CommandError},
    paths::AppPaths,
    profile::{ProfileId, ProfileService},
    proxy::{
        cancel_speed_tests_from_app, replay_selections, DelayJobRegistry, SelectionRepository,
    },
    routing_assets::ensure_runtime_routing_assets,
    runtime::{NetworkSettingsRepository, RoutingPolicy, RuntimeCoordinator, RuntimeMaterializer},
    security::ControllerSecret,
};

const POLL_INTERVAL: Duration = Duration::from_secs(30);
const BASE_DELAY_SECONDS: u64 = 60;
const MAX_DELAY_SECONDS: u64 = 6 * 60 * 60;
const JITTER_PERCENT: u64 = 20;

pub(crate) struct ProfileScheduler {
    cancelled: Arc<AtomicBool>,
    pause_reasons: Arc<Mutex<HashSet<PauseReason>>>,
    cancel_notify: Arc<tokio::sync::Notify>,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) enum PauseReason {
    Update,
    #[allow(dead_code)] // Consumed by the AppHandle transition adapter after IPC is connected.
    TunTransition,
}

impl ProfileScheduler {
    pub(crate) fn start(app: AppHandle) -> Self {
        let cancelled = Arc::new(AtomicBool::new(false));
        let task_cancelled = cancelled.clone();
        let pause_reasons = Arc::new(Mutex::new(HashSet::new()));
        let task_pause_reasons = pause_reasons.clone();
        let cancel_notify = Arc::new(tokio::sync::Notify::new());
        let task_notify = cancel_notify.clone();
        tauri::async_runtime::spawn(async move {
            while !task_cancelled.load(Ordering::Acquire) {
                if !is_paused(&task_pause_reasons) {
                    run_due_batch(app.clone(), task_pause_reasons.clone()).await;
                }
                if tokio::time::timeout(POLL_INTERVAL, task_notify.notified())
                    .await
                    .is_ok()
                {
                    break;
                }
            }
        });
        Self {
            cancelled,
            pause_reasons,
            cancel_notify,
        }
    }

    pub(crate) fn pause(&self, reason: PauseReason) {
        if let Ok(mut reasons) = self.pause_reasons.lock() {
            reasons.insert(reason);
        }
    }

    pub(crate) fn resume(&self, reason: PauseReason) {
        if let Ok(mut reasons) = self.pause_reasons.lock() {
            reasons.remove(&reason);
        }
    }
}

impl Drop for ProfileScheduler {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
        self.cancel_notify.notify_waiters();
    }
}

fn is_paused(reasons: &Mutex<HashSet<PauseReason>>) -> bool {
    reasons.lock().map_or(true, |reasons| !reasons.is_empty())
}

async fn run_due_batch(app: AppHandle, pause_reasons: Arc<Mutex<HashSet<PauseReason>>>) {
    let ids = {
        let service = app.state::<Mutex<ProfileService>>();
        let result = match service.lock() {
            Ok(service) => service.due_subscription_ids(Utc::now()),
            Err(_) => return,
        };
        result
    };

    // 每轮串行处理有限批次，避免应用启动时同时下载所有过期订阅。
    for id in due_batch(ids) {
        if is_paused(&pause_reasons) {
            break;
        }
        let worker_app = app.clone();
        let worker_pause_reasons = pause_reasons.clone();
        let _ = tauri::async_runtime::spawn_blocking(move || {
            run_scheduled_update(&worker_app, id, &worker_pause_reasons)
        })
        .await;
    }
}

fn due_batch(ids: Vec<ProfileId>) -> Vec<ProfileId> {
    ids.into_iter().take(2).collect()
}

fn run_scheduled_update(
    app: &AppHandle,
    id: ProfileId,
    pause_reasons: &Mutex<HashSet<PauseReason>>,
) {
    let _ = app.emit(
        "profile://update-progress",
        ScheduledProgressEvent {
            profile_id: id.to_string(),
            stage: "downloading",
            percent: 15,
        },
    );
    let now = Utc::now();
    let result = (|| -> Result<(), AppError> {
        let coordinator = app.state::<Mutex<RuntimeCoordinator>>();
        let _coordinator = coordinator.lock().map_err(|_| AppError::StateUnavailable)?;
        if is_paused(pause_reasons) {
            return Ok(());
        }
        let delay_jobs = app.state::<Mutex<DelayJobRegistry>>();
        let mut delay_jobs = delay_jobs.lock().map_err(|_| AppError::StateUnavailable)?;
        delay_jobs.cancel_profile(id);
        cancel_speed_tests_from_app(app)?;
        let paths = app.state::<AppPaths>();
        let secret = app.state::<ControllerSecret>();
        let network_settings = app
            .state::<Mutex<NetworkSettingsRepository>>()
            .lock()
            .map_err(|_| AppError::StateUnavailable)?
            .get();
        let profiles = app.state::<Mutex<ProfileService>>();
        let selections = app.state::<Mutex<SelectionRepository>>();
        let mut selections = selections.lock().map_err(|_| AppError::StateUnavailable)?;
        let mut profiles = profiles.lock().map_err(|_| AppError::StateUnavailable)?;
        drop(delay_jobs);
        if !profiles.is_due(id, now) {
            return Ok(());
        }
        profiles.refresh_and_prepare(
            app,
            id,
            &paths.runtime,
            secret.value(),
            now,
            |stage, percent| {
                let _ = app.emit(
                    "profile://update-progress",
                    ScheduledProgressEvent {
                        profile_id: id.to_string(),
                        stage,
                        percent,
                    },
                );
            },
        )?;

        if profiles.active_profile_id() == Some(id) {
            let core = app.state::<Mutex<CoreManager>>();
            let mut core = core.lock().map_err(|_| AppError::StateUnavailable)?;
            let generated = profiles.generated_config_path(id)?;
            let candidate = paths.runtime.join("candidate-active.yaml");
            let tun_settings = app
                .state::<Mutex<crate::tun::TunSettingsRepository>>()
                .lock()
                .map_err(|_| AppError::StateUnavailable)?
                .get();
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
            if let Err(error) = profiles.switch_profile_candidate(
                id,
                &candidate,
                &paths.active_config_file(),
                &paths.previous_active_config_file(),
                &mut *core,
            ) {
                profiles.record_update_error(id, &error, now, random_sample())?;
                return Err(error);
            }
            if core.is_running() {
                replay_selections(&core, &mut selections, id);
            }
        }
        Ok(())
    })();

    let _ = app.emit("profile://list-changed", ());
    if result.is_ok() {
        let _ = app.emit(
            "profile://update-progress",
            ScheduledProgressEvent {
                profile_id: id.to_string(),
                stage: "saved",
                percent: 100,
            },
        );
    } else if let Err(error) = result {
        let error = CommandError::from(error);
        let _ = app.emit(
            "profile://operation-failed",
            ScheduledFailureEvent {
                profile_id: id.to_string(),
                code: error.code,
                message: error.message,
                detail: error.detail,
            },
        );
    }
}

#[derive(Clone, Serialize)]
struct ScheduledProgressEvent {
    profile_id: String,
    stage: &'static str,
    percent: u8,
}

#[derive(Clone, Serialize)]
struct ScheduledFailureEvent {
    profile_id: String,
    code: &'static str,
    message: String,
    detail: Option<String>,
}

pub(crate) fn retry_at(
    now: DateTime<Utc>,
    failures: u32,
    sample: u32,
    retry_after_seconds: Option<u64>,
) -> DateTime<Utc> {
    let exponent = failures.saturating_sub(1).min(31);
    let exponential = BASE_DELAY_SECONDS
        .saturating_mul(1_u64 << exponent)
        .min(MAX_DELAY_SECONDS);
    let minimum = retry_after_seconds
        .unwrap_or(0)
        .min(MAX_DELAY_SECONDS)
        .max(exponential);
    let jitter_cap = minimum.saturating_mul(JITTER_PERCENT) / 100;
    let jitter = if jitter_cap == 0 {
        0
    } else {
        u64::from(sample) % (jitter_cap + 1)
    };
    now + chrono::Duration::seconds((minimum + jitter) as i64)
}

pub(crate) fn is_permanent(error: &AppError) -> bool {
    if let AppError::SubscriptionAttemptsFailed { failure, .. } = error {
        return !matches!(failure, crate::error::SubscriptionFailureClass::Temporary);
    }
    matches!(
        error,
        AppError::SubscriptionAuthentication
            | AppError::SubscriptionUnavailable
            | AppError::SubscriptionTooLarge
            | AppError::SubscriptionEmpty
    )
}

pub(crate) fn public_error_code(error: &AppError) -> &'static str {
    match error {
        AppError::SubscriptionAttemptsFailed { failure, .. } => match failure {
            crate::error::SubscriptionFailureClass::Temporary => "subscription_temporary",
            crate::error::SubscriptionFailureClass::Authentication => "subscription_authentication",
            crate::error::SubscriptionFailureClass::Unavailable => "subscription_unavailable",
            crate::error::SubscriptionFailureClass::TooLarge => "subscription_too_large",
            crate::error::SubscriptionFailureClass::Empty => "subscription_empty",
        },
        AppError::SubscriptionAuthentication => "subscription_authentication",
        AppError::SubscriptionUnavailable => "subscription_unavailable",
        AppError::SubscriptionTooLarge => "subscription_too_large",
        AppError::SubscriptionEmpty => "subscription_empty",
        AppError::InvalidProfileYaml => "invalid_profile_yaml",
        AppError::CoreConfigTestFailed(_) => "core_config_test_failed",
        AppError::CoreConfigTestLaunchFailed => "core_config_test_launch_failed",
        AppError::CoreConfigTestTimeout => "core_config_test_timeout",
        AppError::CoreConfigTestProcessFailed => "core_config_test_process_failed",
        _ => "subscription_temporary",
    }
}

pub(crate) fn public_error_detail(error: &AppError) -> Option<&str> {
    match error {
        AppError::CoreConfigTestFailed(detail) => Some(detail),
        AppError::SubscriptionAttemptsFailed { detail, .. } => Some(detail),
        _ => None,
    }
}

pub(crate) fn retry_after_seconds(error: &AppError) -> Option<u64> {
    match error {
        AppError::SubscriptionTemporaryRetry(seconds) => Some(*seconds),
        AppError::SubscriptionAttemptsFailed { retry_after, .. } => *retry_after,
        _ => None,
    }
}

pub(crate) fn random_sample() -> u32 {
    let mut bytes = [0_u8; 4];
    let _ = getrandom::fill(&mut bytes);
    u32::from_le_bytes(bytes)
}

#[cfg(test)]
mod tests {
    use super::{
        due_batch, is_paused, is_permanent, retry_at, PauseReason, ProfileScheduler,
        MAX_DELAY_SECONDS,
    };
    use crate::error::{AppError, SubscriptionFailureClass};
    use crate::profile::ProfileId;
    use chrono::{TimeZone, Utc};
    use std::{
        collections::HashSet,
        sync::{atomic::Ordering, Arc, Mutex},
    };

    #[test]
    fn backoff_is_deterministic_grows_and_caps() {
        let now = Utc.with_ymd_and_hms(2026, 7, 15, 0, 0, 0).unwrap();
        assert_eq!((retry_at(now, 1, 0, None) - now).num_seconds(), 60);
        assert_eq!((retry_at(now, 2, 0, None) - now).num_seconds(), 120);
        assert_eq!(
            (retry_at(now, u32::MAX, 0, None) - now).num_seconds(),
            MAX_DELAY_SECONDS as i64
        );
    }

    #[test]
    fn jitter_and_retry_after_stay_bounded() {
        let now = Utc.with_ymd_and_hms(2026, 7, 15, 0, 0, 0).unwrap();
        let delay = (retry_at(now, 1, u32::MAX, Some(300)) - now).num_seconds();
        assert!((300..=360).contains(&delay));
        let capped = (retry_at(now, 1, 0, Some(u64::MAX)) - now).num_seconds();
        assert_eq!(capped, MAX_DELAY_SECONDS as i64);
    }

    #[test]
    fn permanent_failures_are_paused() {
        assert!(is_permanent(&AppError::SubscriptionAuthentication));
        assert!(!is_permanent(&AppError::InvalidProfileYaml));
        assert!(!is_permanent(&AppError::CoreConfigTestFailed(
            "invalid cipher".to_string()
        )));
        assert!(!is_permanent(&AppError::CoreConfigTestTimeout));
        assert!(!is_permanent(&AppError::CoreConfigTestLaunchFailed));
        assert!(!is_permanent(&AppError::CoreConfigTestProcessFailed));
        assert!(!is_permanent(&AppError::SubscriptionTemporary));
        assert!(is_permanent(&AppError::SubscriptionAttemptsFailed {
            detail: "direct: HTTP 401".to_string(),
            retry_after: None,
            failure: SubscriptionFailureClass::Authentication,
        }));
    }

    #[test]
    fn overdue_profiles_are_limited_to_a_small_batch() {
        let ids = vec![ProfileId::new(), ProfileId::new(), ProfileId::new()];
        let selected = due_batch(ids.clone());
        assert_eq!(selected, ids[..2]);
    }

    #[test]
    fn dropping_the_scheduler_cancels_its_lifecycle() {
        let cancelled = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let scheduler = ProfileScheduler {
            cancelled: cancelled.clone(),
            pause_reasons: Arc::new(Mutex::new(HashSet::new())),
            cancel_notify: Arc::new(tokio::sync::Notify::new()),
        };
        drop(scheduler);
        assert!(cancelled.load(Ordering::Acquire));
    }

    #[test]
    fn independent_pause_reasons_cannot_resume_each_other() {
        let scheduler = ProfileScheduler {
            cancelled: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            pause_reasons: Arc::new(Mutex::new(HashSet::new())),
            cancel_notify: Arc::new(tokio::sync::Notify::new()),
        };
        scheduler.pause(PauseReason::Update);
        scheduler.pause(PauseReason::TunTransition);
        scheduler.resume(PauseReason::Update);
        assert!(is_paused(&scheduler.pause_reasons));
        scheduler.resume(PauseReason::TunTransition);
        assert!(!is_paused(&scheduler.pause_reasons));
    }
}
