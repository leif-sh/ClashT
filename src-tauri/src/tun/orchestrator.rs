use serde::Serialize;

use crate::error::AppError;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum TunTransitionPhase {
    #[default]
    Disabled,
    Enabling,
    Enabled,
    Disabling,
    RecoveryRequired,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
pub(crate) struct TunTransitionStatus {
    pub(crate) phase: TunTransitionPhase,
    pub(crate) enabled_intent: bool,
    pub(crate) recovery_required: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct RuntimeSnapshot {
    pub(crate) local_core_was_running: bool,
    pub(crate) system_proxy_was_intended: bool,
    pub(crate) fallback_to_system_proxy: bool,
}

pub(crate) trait TunTransitionBackend {
    fn preflight_enable(&mut self) -> Result<RuntimeSnapshot, AppError>;
    fn preflight_disable(&mut self) -> Result<(), AppError>;
    fn prepare_tun_candidate(&mut self) -> Result<(), AppError>;
    fn prepare_local_candidate(&mut self) -> Result<(), AppError>;
    fn pause_background(&mut self) -> Result<(), AppError>;
    fn resume_background(&mut self) -> Result<(), AppError>;
    fn cancel_conflicting_work(&mut self) -> Result<(), AppError>;
    fn restore_system_proxy(&mut self) -> Result<(), AppError>;
    fn stop_local_core(&mut self) -> Result<(), AppError>;
    fn activate_tun_config(&mut self) -> Result<(), AppError>;
    fn activate_local_config(&mut self) -> Result<(), AppError>;
    fn claim_service_owner(&mut self) -> Result<(), AppError>;
    fn release_service_owner(&mut self) -> Result<(), AppError>;
    fn start_service_core(&mut self) -> Result<(), AppError>;
    fn stop_service_core(&mut self) -> Result<(), AppError>;
    fn repair_network_state(&mut self) -> Result<(), AppError>;
    fn start_local_core(&mut self) -> Result<(), AppError>;
    fn replay_runtime(&mut self) -> Result<(), AppError>;
    fn restore_system_proxy_intent(&mut self) -> Result<(), AppError>;
    fn persist_enabled_intent(&mut self, enabled: bool) -> Result<(), AppError>;
}

#[derive(Default)]
pub(crate) struct TunOrchestrator {
    status: TunTransitionStatus,
    enabled_snapshot: Option<RuntimeSnapshot>,
}

#[derive(Default)]
struct EnableProgress {
    background_paused: bool,
    local_config_replaced: bool,
    service_owner_claimed: bool,
    enabled_intent_persisted: bool,
}

#[derive(Default)]
struct DisableProgress {
    local_config_activated: bool,
    service_owner_released: bool,
    local_core_started: bool,
    runtime_replayed: bool,
    system_proxy_intent_restored: bool,
    disabled_intent_persisted: bool,
    background_resumed: bool,
}

impl TunOrchestrator {
    pub(crate) fn status(&self) -> TunTransitionStatus {
        self.status.clone()
    }

    pub(crate) fn restore_enabled(&mut self, snapshot: RuntimeSnapshot) {
        self.enabled_snapshot = Some(snapshot);
        self.status = TunTransitionStatus {
            phase: TunTransitionPhase::Enabled,
            enabled_intent: true,
            recovery_required: false,
        };
    }

    pub(crate) fn mark_startup_recovery_required(&mut self, snapshot: RuntimeSnapshot) {
        self.enabled_snapshot = Some(snapshot);
        self.require_recovery(true);
    }

    pub(crate) fn mark_runtime_recovery_required(&mut self) {
        self.require_recovery(true);
    }

    pub(crate) fn repair(
        &mut self,
        backend: &mut impl TunTransitionBackend,
    ) -> Result<TunTransitionStatus, AppError> {
        if self.status.phase != TunTransitionPhase::RecoveryRequired {
            return Err(AppError::TunTransitionInProgress);
        }
        let snapshot = self.enabled_snapshot.ok_or(AppError::TunRecoveryRequired)?;
        self.status.phase = TunTransitionPhase::Disabling;
        if backend.prepare_local_candidate().is_err()
            || backend.pause_background().is_err()
            || backend.cancel_conflicting_work().is_err()
            || backend.repair_network_state().is_err()
        {
            self.require_recovery(true);
            let _ = backend.resume_background();
            return Err(AppError::TunRecoveryRequired);
        }
        let mut progress = DisableProgress::default();
        if let Err(error) = self.finish_local_recovery(backend, snapshot, &mut progress) {
            if self
                .finish_local_recovery(backend, snapshot, &mut progress)
                .is_err()
            {
                self.require_recovery(true);
                let _ = backend.resume_background();
                return Err(AppError::TunRecoveryRequired);
            }
            self.enabled_snapshot = None;
            self.status = TunTransitionStatus::default();
            return Err(error);
        }
        self.enabled_snapshot = None;
        self.status = TunTransitionStatus::default();
        Ok(self.status())
    }

    pub(crate) fn enable(
        &mut self,
        backend: &mut impl TunTransitionBackend,
    ) -> Result<TunTransitionStatus, AppError> {
        if self.status.phase != TunTransitionPhase::Disabled {
            return Err(AppError::TunTransitionInProgress);
        }
        self.status.phase = TunTransitionPhase::Enabling;
        let snapshot = match backend.preflight_enable() {
            Ok(snapshot) => snapshot,
            Err(error) => {
                self.status.phase = TunTransitionPhase::Disabled;
                return Err(error);
            }
        };
        if let Err(error) = backend.prepare_tun_candidate() {
            self.status.phase = TunTransitionPhase::Disabled;
            return Err(error);
        }

        let mut progress = EnableProgress::default();
        let result = (|| {
            backend.pause_background()?;
            progress.background_paused = true;
            backend.cancel_conflicting_work()?;
            backend.restore_system_proxy()?;
            if snapshot.local_core_was_running {
                backend.stop_local_core()?;
            }
            backend.activate_tun_config()?;
            progress.local_config_replaced = true;
            backend.claim_service_owner()?;
            progress.service_owner_claimed = true;
            backend.start_service_core()?;
            backend.replay_runtime()?;
            backend.persist_enabled_intent(true)?;
            progress.enabled_intent_persisted = true;
            backend.resume_background()?;
            progress.background_paused = false;
            Ok(())
        })();

        if let Err(error) = result {
            return match self.rollback_enable(backend, snapshot, &progress) {
                Ok(()) => Err(error),
                Err(()) => Err(AppError::TunRecoveryRequired),
            };
        }

        self.enabled_snapshot = Some(snapshot);
        self.status = TunTransitionStatus {
            phase: TunTransitionPhase::Enabled,
            enabled_intent: true,
            recovery_required: false,
        };
        Ok(self.status())
    }

    pub(crate) fn disable(
        &mut self,
        backend: &mut impl TunTransitionBackend,
    ) -> Result<TunTransitionStatus, AppError> {
        if self.status.phase != TunTransitionPhase::Enabled {
            return Err(AppError::TunTransitionInProgress);
        }
        let snapshot = self.enabled_snapshot.ok_or(AppError::TunRecoveryRequired)?;
        self.status.phase = TunTransitionPhase::Disabling;
        if let Err(error) = backend.preflight_disable() {
            self.status.phase = TunTransitionPhase::Enabled;
            return Err(error);
        }
        if let Err(error) = backend.prepare_local_candidate() {
            self.status.phase = TunTransitionPhase::Enabled;
            return Err(error);
        }
        if let Err(error) = backend.pause_background() {
            self.status.phase = TunTransitionPhase::Enabled;
            return Err(error);
        }

        if let Err(error) = backend.cancel_conflicting_work() {
            let _ = backend.resume_background();
            self.status.phase = TunTransitionPhase::Enabled;
            return Err(error);
        }
        if backend.stop_service_core().is_err() {
            self.require_recovery(true);
            let _ = backend.resume_background();
            return Err(AppError::TunRecoveryRequired);
        }

        let mut progress = DisableProgress::default();
        if let Err(error) = self.finish_local_recovery(backend, snapshot, &mut progress) {
            if self
                .finish_local_recovery(backend, snapshot, &mut progress)
                .is_err()
            {
                self.require_recovery(true);
                let _ = backend.resume_background();
                return Err(AppError::TunRecoveryRequired);
            }
            self.enabled_snapshot = None;
            self.status = TunTransitionStatus::default();
            return Err(error);
        }

        self.enabled_snapshot = None;
        self.status = TunTransitionStatus::default();
        Ok(self.status())
    }

    fn rollback_enable(
        &mut self,
        backend: &mut impl TunTransitionBackend,
        snapshot: RuntimeSnapshot,
        progress: &EnableProgress,
    ) -> Result<(), ()> {
        let mut failed = false;
        if progress.service_owner_claimed {
            match backend.stop_service_core() {
                Ok(()) => failed |= backend.release_service_owner().is_err(),
                Err(_) => failed = true,
            }
        }
        if progress.local_config_replaced && backend.activate_local_config().is_err() {
            failed = true;
        }
        let fallback_to_system_proxy = snapshot.fallback_to_system_proxy;
        let restore_local_runtime = snapshot.local_core_was_running || fallback_to_system_proxy;
        if !failed && restore_local_runtime && backend.start_local_core().is_err() {
            failed = true;
        }
        if !failed && restore_local_runtime && backend.replay_runtime().is_err() {
            failed = true;
        }
        if !failed && fallback_to_system_proxy && backend.restore_system_proxy_intent().is_err() {
            failed = true;
        }
        let mut enabled_intent = progress.enabled_intent_persisted;
        match backend.persist_enabled_intent(false) {
            Ok(()) => enabled_intent = false,
            Err(_) => failed = true,
        }
        if progress.background_paused && backend.resume_background().is_err() {
            failed = true;
        }
        if failed {
            self.require_recovery(enabled_intent);
            Err(())
        } else {
            self.enabled_snapshot = None;
            self.status = TunTransitionStatus::default();
            Ok(())
        }
    }

    fn finish_local_recovery(
        &mut self,
        backend: &mut impl TunTransitionBackend,
        snapshot: RuntimeSnapshot,
        progress: &mut DisableProgress,
    ) -> Result<(), AppError> {
        if !progress.local_config_activated {
            backend.activate_local_config()?;
            progress.local_config_activated = true;
        }
        if !progress.service_owner_released {
            backend.release_service_owner()?;
            progress.service_owner_released = true;
        }
        if snapshot.local_core_was_running && !progress.local_core_started {
            backend.start_local_core()?;
            progress.local_core_started = true;
        }
        if snapshot.local_core_was_running && !progress.runtime_replayed {
            backend.replay_runtime()?;
            progress.runtime_replayed = true;
        }
        if snapshot.system_proxy_was_intended && !progress.system_proxy_intent_restored {
            backend.restore_system_proxy_intent()?;
            progress.system_proxy_intent_restored = true;
        }
        if !progress.disabled_intent_persisted {
            backend.persist_enabled_intent(false)?;
            progress.disabled_intent_persisted = true;
        }
        if !progress.background_resumed {
            backend.resume_background()?;
            progress.background_resumed = true;
        }
        Ok(())
    }

    fn require_recovery(&mut self, enabled_intent: bool) {
        self.status = TunTransitionStatus {
            phase: TunTransitionPhase::RecoveryRequired,
            enabled_intent,
            recovery_required: true,
        };
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};

    use super::*;

    #[derive(Default)]
    struct FakeBackend {
        actions: Vec<&'static str>,
        fail_once: HashSet<&'static str>,
        calls: HashMap<&'static str, usize>,
        snapshot: Option<RuntimeSnapshot>,
    }

    impl FakeBackend {
        fn with_snapshot() -> Self {
            Self {
                snapshot: Some(RuntimeSnapshot {
                    local_core_was_running: true,
                    system_proxy_was_intended: true,
                    fallback_to_system_proxy: true,
                }),
                ..Self::default()
            }
        }

        fn step(&mut self, name: &'static str) -> Result<(), AppError> {
            self.actions.push(name);
            *self.calls.entry(name).or_default() += 1;
            if self.fail_once.remove(name) {
                Err(AppError::StateUnavailable)
            } else {
                Ok(())
            }
        }
    }

    macro_rules! step {
        ($name:ident, $label:literal) => {
            fn $name(&mut self) -> Result<(), AppError> {
                self.step($label)
            }
        };
    }

    impl TunTransitionBackend for FakeBackend {
        fn preflight_enable(&mut self) -> Result<RuntimeSnapshot, AppError> {
            self.step("preflight_enable")?;
            self.snapshot.ok_or(AppError::StateUnavailable)
        }
        step!(preflight_disable, "preflight_disable");
        step!(prepare_tun_candidate, "prepare_tun_candidate");
        step!(prepare_local_candidate, "prepare_local_candidate");
        step!(pause_background, "pause_background");
        step!(resume_background, "resume_background");
        step!(cancel_conflicting_work, "cancel_conflicting_work");
        step!(restore_system_proxy, "restore_system_proxy");
        step!(stop_local_core, "stop_local_core");
        step!(activate_tun_config, "activate_tun_config");
        step!(activate_local_config, "activate_local_config");
        step!(claim_service_owner, "claim_service_owner");
        step!(release_service_owner, "release_service_owner");
        step!(start_service_core, "start_service_core");
        step!(stop_service_core, "stop_service_core");
        step!(repair_network_state, "repair_network_state");
        step!(start_local_core, "start_local_core");
        step!(replay_runtime, "replay_runtime");
        step!(restore_system_proxy_intent, "restore_system_proxy_intent");
        fn persist_enabled_intent(&mut self, enabled: bool) -> Result<(), AppError> {
            self.step(if enabled {
                "persist_enabled"
            } else {
                "persist_disabled"
            })
        }
    }

    #[test]
    fn enable_and_disable_commit_intent_only_after_runtime_cutover() {
        let mut backend = FakeBackend::with_snapshot();
        let mut orchestrator = TunOrchestrator::default();

        assert_eq!(
            orchestrator.enable(&mut backend).unwrap().phase,
            TunTransitionPhase::Enabled
        );
        assert_eq!(
            orchestrator.disable(&mut backend).unwrap().phase,
            TunTransitionPhase::Disabled
        );
        let enabled_commit = backend
            .actions
            .iter()
            .position(|action| *action == "persist_enabled")
            .unwrap();
        let service_start = backend
            .actions
            .iter()
            .position(|action| *action == "start_service_core")
            .unwrap();
        assert!(service_start < enabled_commit);
        assert_eq!(backend.actions.last(), Some(&"resume_background"));
    }

    #[test]
    fn one_hundred_enable_disable_cycles_finish_in_local_mode() {
        let mut backend = FakeBackend::with_snapshot();
        let mut orchestrator = TunOrchestrator::default();

        for cycle in 1..=100 {
            assert_eq!(
                orchestrator.enable(&mut backend).unwrap().phase,
                TunTransitionPhase::Enabled,
                "enable cycle {cycle}"
            );
            assert_eq!(
                orchestrator.disable(&mut backend).unwrap().phase,
                TunTransitionPhase::Disabled,
                "disable cycle {cycle}"
            );
        }

        assert!(!orchestrator.status().enabled_intent);
        assert!(!orchestrator.status().recovery_required);
        for action in [
            "claim_service_owner",
            "start_service_core",
            "stop_service_core",
            "release_service_owner",
            "start_local_core",
        ] {
            assert_eq!(backend.calls.get(action), Some(&100), "{action}");
        }
        assert_eq!(backend.calls.get("repair_network_state"), None);
    }

    #[test]
    fn every_enable_cutover_failure_rolls_back_to_local_mode() {
        for failed_step in [
            "pause_background",
            "cancel_conflicting_work",
            "restore_system_proxy",
            "stop_local_core",
            "activate_tun_config",
            "claim_service_owner",
            "start_service_core",
            "replay_runtime",
            "persist_enabled",
            "resume_background",
        ] {
            let mut backend = FakeBackend::with_snapshot();
            backend.fail_once.insert(failed_step);
            let mut orchestrator = TunOrchestrator::default();

            assert!(orchestrator.enable(&mut backend).is_err(), "{failed_step}");
            assert_eq!(
                orchestrator.status().phase,
                TunTransitionPhase::Disabled,
                "{failed_step}"
            );
            assert!(!orchestrator.status().enabled_intent, "{failed_step}");
        }
    }

    #[test]
    fn rollback_failure_enters_recovery_required_without_claiming_local_success() {
        let mut backend = FakeBackend::with_snapshot();
        backend
            .fail_once
            .extend(["start_service_core", "stop_service_core"]);
        let mut orchestrator = TunOrchestrator::default();

        assert!(matches!(
            orchestrator.enable(&mut backend),
            Err(AppError::TunRecoveryRequired)
        ));
        assert_eq!(
            orchestrator.status().phase,
            TunTransitionPhase::RecoveryRequired
        );
        assert!(!backend.actions.contains(&"start_local_core"));
    }

    #[test]
    fn failed_tun_start_uses_confirmed_system_proxy_fallback() {
        let mut backend = FakeBackend {
            snapshot: Some(RuntimeSnapshot {
                local_core_was_running: false,
                system_proxy_was_intended: false,
                fallback_to_system_proxy: true,
            }),
            ..FakeBackend::default()
        };
        backend.fail_once.insert("start_service_core");
        let mut orchestrator = TunOrchestrator::default();

        assert!(orchestrator.enable(&mut backend).is_err());
        for action in [
            "activate_local_config",
            "release_service_owner",
            "start_local_core",
            "replay_runtime",
            "restore_system_proxy_intent",
        ] {
            assert!(backend.actions.contains(&action), "{action}");
        }
        assert_eq!(orchestrator.status().phase, TunTransitionPhase::Disabled);
    }

    #[test]
    fn persisted_runtime_snapshot_restores_enabled_state_or_fails_closed() {
        let snapshot = RuntimeSnapshot {
            local_core_was_running: true,
            system_proxy_was_intended: true,
            fallback_to_system_proxy: false,
        };
        let mut orchestrator = TunOrchestrator::default();
        orchestrator.restore_enabled(snapshot);
        assert_eq!(orchestrator.status().phase, TunTransitionPhase::Enabled);
        assert!(orchestrator.status().enabled_intent);

        orchestrator.mark_startup_recovery_required(snapshot);
        assert_eq!(
            orchestrator.status().phase,
            TunTransitionPhase::RecoveryRequired
        );
        assert!(orchestrator.status().enabled_intent);
        assert!(orchestrator.status().recovery_required);
    }

    #[test]
    fn repair_cleans_service_state_before_restoring_local_runtime() {
        let snapshot = RuntimeSnapshot {
            local_core_was_running: true,
            system_proxy_was_intended: true,
            fallback_to_system_proxy: true,
        };
        let mut orchestrator = TunOrchestrator::default();
        orchestrator.mark_startup_recovery_required(snapshot);
        let mut backend = FakeBackend::with_snapshot();

        assert_eq!(
            orchestrator.repair(&mut backend).unwrap().phase,
            TunTransitionPhase::Disabled
        );
        let repair = backend
            .actions
            .iter()
            .position(|action| *action == "repair_network_state")
            .unwrap();
        let release = backend
            .actions
            .iter()
            .position(|action| *action == "release_service_owner")
            .unwrap();
        assert!(repair < release);
        assert_eq!(backend.actions.last(), Some(&"resume_background"));
    }

    #[test]
    fn repair_failure_never_claims_disabled() {
        let snapshot = RuntimeSnapshot {
            local_core_was_running: true,
            system_proxy_was_intended: true,
            fallback_to_system_proxy: true,
        };
        let mut orchestrator = TunOrchestrator::default();
        orchestrator.mark_startup_recovery_required(snapshot);
        let mut backend = FakeBackend::with_snapshot();
        backend.fail_once.insert("repair_network_state");

        assert!(matches!(
            orchestrator.repair(&mut backend),
            Err(AppError::TunRecoveryRequired)
        ));
        assert_eq!(
            orchestrator.status().phase,
            TunTransitionPhase::RecoveryRequired
        );
        assert!(!backend.actions.contains(&"release_service_owner"));
    }

    #[test]
    fn service_stop_failure_blocks_disable_and_local_core_start() {
        let mut backend = FakeBackend::with_snapshot();
        let mut orchestrator = TunOrchestrator::default();
        orchestrator.enable(&mut backend).unwrap();
        backend.fail_once.insert("stop_service_core");
        backend.actions.clear();

        assert!(matches!(
            orchestrator.disable(&mut backend),
            Err(AppError::TunRecoveryRequired)
        ));
        assert!(!backend.actions.contains(&"start_local_core"));
        assert_eq!(
            orchestrator.status().phase,
            TunTransitionPhase::RecoveryRequired
        );
    }

    #[test]
    fn disable_prepare_failures_leave_the_running_service_owned() {
        for failed_step in [
            "preflight_disable",
            "prepare_local_candidate",
            "pause_background",
            "cancel_conflicting_work",
        ] {
            let mut backend = FakeBackend::with_snapshot();
            let mut orchestrator = TunOrchestrator::default();
            orchestrator.enable(&mut backend).unwrap();
            backend.fail_once.insert(failed_step);
            backend.actions.clear();

            assert!(orchestrator.disable(&mut backend).is_err(), "{failed_step}");
            assert_eq!(
                orchestrator.status().phase,
                TunTransitionPhase::Enabled,
                "{failed_step}"
            );
            assert!(!backend.actions.contains(&"start_local_core"));
        }
    }

    #[test]
    fn disable_post_stop_failures_retry_forward_to_safe_local_mode() {
        for failed_step in [
            "activate_local_config",
            "release_service_owner",
            "start_local_core",
            "replay_runtime",
            "restore_system_proxy_intent",
            "persist_disabled",
            "resume_background",
        ] {
            let mut backend = FakeBackend::with_snapshot();
            let mut orchestrator = TunOrchestrator::default();
            orchestrator.enable(&mut backend).unwrap();
            backend.fail_once.insert(failed_step);
            backend.actions.clear();

            assert!(orchestrator.disable(&mut backend).is_err(), "{failed_step}");
            assert_eq!(
                orchestrator.status().phase,
                TunTransitionPhase::Disabled,
                "{failed_step}"
            );
            assert!(!orchestrator.status().enabled_intent, "{failed_step}");
        }
    }

    #[test]
    fn disable_retry_does_not_repeat_completed_side_effects() {
        let mut backend = FakeBackend::with_snapshot();
        let mut orchestrator = TunOrchestrator::default();
        orchestrator.enable(&mut backend).unwrap();
        backend.fail_once.insert("restore_system_proxy_intent");
        backend.actions.clear();

        assert!(orchestrator.disable(&mut backend).is_err());
        for action in [
            "activate_local_config",
            "release_service_owner",
            "start_local_core",
            "replay_runtime",
        ] {
            assert_eq!(
                backend
                    .actions
                    .iter()
                    .filter(|item| **item == action)
                    .count(),
                1,
                "{action} was repeated"
            );
        }
        assert_eq!(
            backend
                .actions
                .iter()
                .filter(|item| **item == "restore_system_proxy_intent")
                .count(),
            2
        );
    }
}
