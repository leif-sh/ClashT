use std::{
    collections::BTreeSet,
    net::IpAddr,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

pub const MAX_MANAGED_NETWORK_OBJECTS: usize = 256;
pub const NETWORK_CHANGE_DEBOUNCE: Duration = Duration::from_secs(2);
pub const RECOVERY_RETRY_DELAYS: [Duration; 3] = [
    Duration::from_secs(1),
    Duration::from_secs(3),
    Duration::from_secs(10),
];

#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(
    deny_unknown_fields,
    tag = "type",
    content = "identity",
    rename_all = "snake_case"
)]
pub enum NetworkObjectId {
    Adapter {
        interface_luid: u64,
        interface_guid: Uuid,
    },
    Route {
        interface_luid: u64,
        destination: IpAddr,
        prefix_length: u8,
        next_hop: IpAddr,
        metric: u32,
    },
    DnsServer {
        interface_luid: u64,
        server: IpAddr,
    },
    FirewallRule {
        rule_id: Uuid,
    },
}

#[derive(Debug, Eq, Error, PartialEq)]
pub enum NetworkInventoryError {
    #[error("managed network object identity is invalid")]
    InvalidIdentity,
    #[error("managed network object inventory exceeds its fixed limit")]
    TooManyObjects,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum NetworkRecoveryPhase {
    #[default]
    Idle,
    Debouncing,
    WaitingRetry,
    RecoveryRequired,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct NetworkRecoveryStatus {
    pub phase: NetworkRecoveryPhase,
    pub attempts: u8,
}

#[derive(Debug, Eq, Error, PartialEq)]
pub enum NetworkRecoveryError {
    #[error("network recovery backend operation failed")]
    Backend,
}

pub trait NetworkRecoveryBackend {
    fn health_check(&mut self) -> Result<bool, NetworkRecoveryError>;
    fn record_recovery_attempt(&mut self, attempts: u8) -> Result<(), NetworkRecoveryError>;
    fn restart_and_check(&mut self) -> Result<bool, NetworkRecoveryError>;
    fn stop_core(&mut self) -> Result<(), NetworkRecoveryError>;
    fn cleanup_managed_objects(&mut self) -> Result<(), NetworkRecoveryError>;
}

#[derive(Default)]
pub struct NetworkRecoveryController {
    status: NetworkRecoveryStatus,
    next_action_at: Option<Instant>,
}

impl NetworkRecoveryController {
    pub fn status(&self) -> NetworkRecoveryStatus {
        self.status
    }

    pub fn notify_network_change(&mut self, now: Instant) -> NetworkRecoveryStatus {
        if matches!(
            self.status.phase,
            NetworkRecoveryPhase::Idle | NetworkRecoveryPhase::Debouncing
        ) {
            self.status = NetworkRecoveryStatus {
                phase: NetworkRecoveryPhase::Debouncing,
                attempts: 0,
            };
            self.next_action_at = Some(now + NETWORK_CHANGE_DEBOUNCE);
        }
        self.status()
    }

    pub fn tick(
        &mut self,
        now: Instant,
        backend: &mut impl NetworkRecoveryBackend,
    ) -> Result<NetworkRecoveryStatus, NetworkRecoveryError> {
        if self.next_action_at.is_some_and(|due| now < due) {
            return Ok(self.status());
        }
        match self.status.phase {
            NetworkRecoveryPhase::Idle | NetworkRecoveryPhase::RecoveryRequired => {
                Ok(self.status())
            }
            NetworkRecoveryPhase::Debouncing => {
                if backend.health_check().unwrap_or(false) {
                    self.reset();
                } else {
                    self.status.phase = NetworkRecoveryPhase::WaitingRetry;
                    self.next_action_at = Some(now + RECOVERY_RETRY_DELAYS[0]);
                }
                Ok(self.status())
            }
            NetworkRecoveryPhase::WaitingRetry => self.attempt_recovery(now, backend),
        }
    }

    pub fn repair(
        &mut self,
        backend: &mut impl NetworkRecoveryBackend,
    ) -> Result<NetworkRecoveryStatus, NetworkRecoveryError> {
        if self.status.phase != NetworkRecoveryPhase::RecoveryRequired {
            return Ok(self.status());
        }
        backend.stop_core()?;
        backend.cleanup_managed_objects()?;
        self.reset();
        Ok(self.status())
    }

    fn attempt_recovery(
        &mut self,
        now: Instant,
        backend: &mut impl NetworkRecoveryBackend,
    ) -> Result<NetworkRecoveryStatus, NetworkRecoveryError> {
        let attempts = self.status.attempts.saturating_add(1);
        if let Err(error) = backend.record_recovery_attempt(attempts) {
            self.require_recovery();
            return Err(error);
        }
        self.status.attempts = attempts;
        if backend.restart_and_check().unwrap_or(false) {
            self.reset();
            return Ok(self.status());
        }
        if usize::from(attempts) < RECOVERY_RETRY_DELAYS.len() {
            self.next_action_at = Some(now + RECOVERY_RETRY_DELAYS[usize::from(attempts)]);
            return Ok(self.status());
        }

        self.require_recovery();
        backend.stop_core()?;
        backend.cleanup_managed_objects()?;
        Ok(self.status())
    }

    fn require_recovery(&mut self) {
        self.status.phase = NetworkRecoveryPhase::RecoveryRequired;
        self.next_action_at = None;
    }

    fn reset(&mut self) {
        self.status = NetworkRecoveryStatus::default();
        self.next_action_at = None;
    }
}

pub fn validate_inventory(
    objects: &BTreeSet<NetworkObjectId>,
) -> Result<(), NetworkInventoryError> {
    if objects.len() > MAX_MANAGED_NETWORK_OBJECTS {
        return Err(NetworkInventoryError::TooManyObjects);
    }
    for object in objects {
        match object {
            NetworkObjectId::Adapter { interface_luid, .. }
            | NetworkObjectId::DnsServer { interface_luid, .. }
                if *interface_luid == 0 =>
            {
                return Err(NetworkInventoryError::InvalidIdentity);
            }
            NetworkObjectId::Route {
                interface_luid,
                destination,
                prefix_length,
                next_hop,
                ..
            } if *interface_luid == 0
                || destination.is_ipv4() != next_hop.is_ipv4()
                || (*prefix_length > 32 && destination.is_ipv4())
                || (*prefix_length > 128 && destination.is_ipv6()) =>
            {
                return Err(NetworkInventoryError::InvalidIdentity);
            }
            _ => {}
        }
    }
    Ok(())
}

pub fn created_objects(
    before: &BTreeSet<NetworkObjectId>,
    after: &BTreeSet<NetworkObjectId>,
) -> Result<BTreeSet<NetworkObjectId>, NetworkInventoryError> {
    validate_inventory(before)?;
    validate_inventory(after)?;
    let created = after.difference(before).cloned().collect();
    validate_inventory(&created)?;
    Ok(created)
}

pub fn cleanup_targets(
    managed: &BTreeSet<NetworkObjectId>,
    current: &BTreeSet<NetworkObjectId>,
) -> Result<BTreeSet<NetworkObjectId>, NetworkInventoryError> {
    validate_inventory(managed)?;
    validate_inventory(current)?;
    Ok(managed.intersection(current).cloned().collect())
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use super::*;

    #[derive(Default)]
    struct FakeRecoveryBackend {
        actions: Vec<String>,
        healthy: bool,
        restart_results: VecDeque<Result<bool, NetworkRecoveryError>>,
        fail_record: bool,
        fail_stop: bool,
        fail_cleanup: bool,
    }

    impl NetworkRecoveryBackend for FakeRecoveryBackend {
        fn health_check(&mut self) -> Result<bool, NetworkRecoveryError> {
            self.actions.push("health_check".into());
            Ok(self.healthy)
        }

        fn record_recovery_attempt(&mut self, attempts: u8) -> Result<(), NetworkRecoveryError> {
            self.actions.push(format!("record_attempt_{attempts}"));
            if self.fail_record {
                Err(NetworkRecoveryError::Backend)
            } else {
                Ok(())
            }
        }

        fn restart_and_check(&mut self) -> Result<bool, NetworkRecoveryError> {
            self.actions.push("restart_and_check".into());
            self.restart_results.pop_front().unwrap_or(Ok(false))
        }

        fn stop_core(&mut self) -> Result<(), NetworkRecoveryError> {
            self.actions.push("stop_core".into());
            if self.fail_stop {
                Err(NetworkRecoveryError::Backend)
            } else {
                Ok(())
            }
        }

        fn cleanup_managed_objects(&mut self) -> Result<(), NetworkRecoveryError> {
            self.actions.push("cleanup_managed_objects".into());
            if self.fail_cleanup {
                Err(NetworkRecoveryError::Backend)
            } else {
                Ok(())
            }
        }
    }

    fn route(interface_luid: u64, metric: u32) -> NetworkObjectId {
        NetworkObjectId::Route {
            interface_luid,
            destination: "0.0.0.0".parse().unwrap(),
            prefix_length: 0,
            next_hop: "10.0.0.1".parse().unwrap(),
            metric,
        }
    }

    #[test]
    fn snapshot_diff_and_cleanup_preserve_external_changes() {
        let existing = route(7, 10);
        let managed = route(9, 20);
        let external = route(11, 30);
        let before = BTreeSet::from([existing.clone()]);
        let after = BTreeSet::from([existing.clone(), managed.clone()]);
        assert_eq!(
            created_objects(&before, &after).unwrap(),
            BTreeSet::from([managed.clone()])
        );

        let current = BTreeSet::from([existing, managed.clone(), external.clone()]);
        assert_eq!(
            cleanup_targets(&BTreeSet::from([managed.clone()]), &current).unwrap(),
            BTreeSet::from([managed])
        );
        assert!(current.contains(&external));
    }

    #[test]
    fn cleanup_skips_managed_objects_that_no_longer_match() {
        let original = route(9, 20);
        let externally_replaced = route(9, 21);
        let targets = cleanup_targets(
            &BTreeSet::from([original]),
            &BTreeSet::from([externally_replaced]),
        )
        .unwrap();
        assert!(targets.is_empty());
    }

    #[test]
    fn invalid_or_unbounded_identities_are_rejected() {
        assert_eq!(
            validate_inventory(&BTreeSet::from([route(0, 1)])),
            Err(NetworkInventoryError::InvalidIdentity)
        );
        let objects = (0..=MAX_MANAGED_NETWORK_OBJECTS)
            .map(|index| route(index as u64 + 1, index as u32))
            .collect();
        assert_eq!(
            validate_inventory(&objects),
            Err(NetworkInventoryError::TooManyObjects)
        );
    }

    #[test]
    fn network_changes_are_debounced_and_a_healthy_core_never_restarts() {
        let start = Instant::now();
        let mut controller = NetworkRecoveryController::default();
        let mut backend = FakeRecoveryBackend {
            healthy: true,
            ..FakeRecoveryBackend::default()
        };
        controller.notify_network_change(start);
        controller.notify_network_change(start + Duration::from_secs(1));
        assert_eq!(
            controller
                .tick(start + Duration::from_millis(2_999), &mut backend)
                .unwrap()
                .phase,
            NetworkRecoveryPhase::Debouncing
        );
        assert!(backend.actions.is_empty());
        assert_eq!(
            controller
                .tick(start + Duration::from_secs(3), &mut backend)
                .unwrap(),
            NetworkRecoveryStatus::default()
        );
        assert_eq!(backend.actions, ["health_check"]);
    }

    #[test]
    fn recovery_uses_exact_backoff_and_stops_after_three_failures() {
        let start = Instant::now();
        let mut controller = NetworkRecoveryController::default();
        let mut backend = FakeRecoveryBackend::default();
        controller.notify_network_change(start);
        controller
            .tick(start + NETWORK_CHANGE_DEBOUNCE, &mut backend)
            .unwrap();

        for (attempt, elapsed) in [(1, 3), (2, 6), (3, 16)] {
            let status = controller
                .tick(start + Duration::from_secs(elapsed), &mut backend)
                .unwrap();
            assert_eq!(status.attempts, attempt);
        }
        assert_eq!(
            controller.status().phase,
            NetworkRecoveryPhase::RecoveryRequired
        );
        assert_eq!(
            backend.actions,
            [
                "health_check",
                "record_attempt_1",
                "restart_and_check",
                "record_attempt_2",
                "restart_and_check",
                "record_attempt_3",
                "restart_and_check",
                "stop_core",
                "cleanup_managed_objects",
            ]
        );
    }

    #[test]
    fn successful_retry_resets_the_budget_and_manual_repair_is_idempotent() {
        let start = Instant::now();
        let mut controller = NetworkRecoveryController::default();
        let mut backend = FakeRecoveryBackend {
            restart_results: VecDeque::from([Ok(true)]),
            ..FakeRecoveryBackend::default()
        };
        controller.notify_network_change(start);
        controller
            .tick(start + NETWORK_CHANGE_DEBOUNCE, &mut backend)
            .unwrap();
        assert_eq!(
            controller
                .tick(start + Duration::from_secs(3), &mut backend)
                .unwrap(),
            NetworkRecoveryStatus::default()
        );
        assert_eq!(
            controller.repair(&mut backend).unwrap(),
            NetworkRecoveryStatus::default()
        );
        assert!(!backend.actions.contains(&"stop_core".into()));
    }

    #[test]
    fn persistence_or_cleanup_failures_stay_recovery_required() {
        let start = Instant::now();
        let mut controller = NetworkRecoveryController::default();
        let mut backend = FakeRecoveryBackend {
            fail_record: true,
            ..FakeRecoveryBackend::default()
        };
        controller.notify_network_change(start);
        controller
            .tick(start + NETWORK_CHANGE_DEBOUNCE, &mut backend)
            .unwrap();
        assert_eq!(
            controller.tick(start + Duration::from_secs(3), &mut backend),
            Err(NetworkRecoveryError::Backend)
        );
        assert_eq!(
            controller.status().phase,
            NetworkRecoveryPhase::RecoveryRequired
        );

        backend.fail_record = false;
        backend.fail_cleanup = true;
        assert_eq!(
            controller.repair(&mut backend),
            Err(NetworkRecoveryError::Backend)
        );
        assert_eq!(
            controller.status().phase,
            NetworkRecoveryPhase::RecoveryRequired
        );
    }
}
