use crate::{
    error::AppError,
    system_proxy::{
        guard::{ProxyGuard, ProxyGuardPhase},
        model::SystemProxyState,
        ProxyGuardRepository, SystemProxyStatus, WindowsProxyBackend, WindowsProxySnapshot,
    },
};

const LOCAL_PROXY_SERVER: &str = "127.0.0.1:7890";

pub(crate) struct SystemProxyService {
    repository: ProxyGuardRepository,
    backend: Box<dyn WindowsProxyBackend>,
    intended_enabled: bool,
}

#[cfg(test)]
#[allow(clippy::items_after_test_module)]
mod tests {
    use std::{
        fs,
        path::PathBuf,
        sync::{Arc, Mutex},
    };

    use crate::{
        error::AppError,
        system_proxy::{
            guard::ProxyGuardPhase, ProxyGuardRepository, SystemProxyState, WindowsProxyBackend,
            WindowsProxySnapshot,
        },
    };

    use super::SystemProxyService;

    #[derive(Clone)]
    struct FakeBackend {
        state: Arc<Mutex<WindowsProxySnapshot>>,
        guard_path: Option<PathBuf>,
        checked_prepared: Arc<Mutex<bool>>,
        fail_next_write: Arc<Mutex<bool>>,
    }

    impl WindowsProxyBackend for FakeBackend {
        fn read(&self) -> Result<WindowsProxySnapshot, AppError> {
            Ok(self.state.lock().unwrap().clone())
        }

        fn write(&self, snapshot: &WindowsProxySnapshot) -> Result<(), AppError> {
            if let Some(path) = &self.guard_path {
                let mut checked = self.checked_prepared.lock().unwrap();
                if !*checked {
                    let value: serde_json::Value =
                        serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
                    assert_eq!(value["phase"], "prepared");
                    *checked = true;
                }
            }
            let mut fail = self.fail_next_write.lock().unwrap();
            if *fail {
                *fail = false;
                return Err(AppError::SystemProxyWriteFailed);
            }
            *self.state.lock().unwrap() = snapshot.clone();
            Ok(())
        }

        fn refresh(&self) -> Result<(), AppError> {
            Ok(())
        }
    }

    fn initial() -> WindowsProxySnapshot {
        WindowsProxySnapshot {
            proxy_enable: false,
            proxy_server: Some("old:8080".into()),
            proxy_override: Some("old.local".into()),
            auto_config_url: Some("https://pac.example/proxy.pac".into()),
            auto_detect: Some(true),
        }
    }

    fn setup(
        check_prepared: bool,
    ) -> (
        tempfile::TempDir,
        SystemProxyService,
        Arc<Mutex<WindowsProxySnapshot>>,
        Arc<Mutex<bool>>,
    ) {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("proxy-guard.json");
        let state = Arc::new(Mutex::new(initial()));
        let fail = Arc::new(Mutex::new(false));
        let backend = FakeBackend {
            state: state.clone(),
            guard_path: check_prepared.then_some(path.clone()),
            checked_prepared: Arc::new(Mutex::new(false)),
            fail_next_write: fail.clone(),
        };
        let service =
            SystemProxyService::new(ProxyGuardRepository::load(path).unwrap(), Box::new(backend));
        (root, service, state, fail)
    }

    #[test]
    fn prepares_guard_before_applying_and_restores_exact_snapshot() {
        let (_root, mut service, state, _fail) = setup(true);
        let enabled = service
            .enable(&["localhost".into(), "<local>".into()])
            .unwrap();
        assert_eq!(enabled.state, SystemProxyState::Managed);
        let applied = state.lock().unwrap().clone();
        assert!(applied.proxy_enable);
        assert_eq!(applied.proxy_server.as_deref(), Some("127.0.0.1:7890"));
        assert_eq!(applied.auto_config_url, initial().auto_config_url);
        assert_eq!(applied.auto_detect, initial().auto_detect);

        service.update_bypass(&["updated.local".into()]).unwrap();
        assert_eq!(
            state.lock().unwrap().proxy_override.as_deref(),
            Some("updated.local")
        );

        let disabled = service.disable().unwrap();
        assert_eq!(disabled.state, SystemProxyState::Disabled);
        assert_eq!(*state.lock().unwrap(), initial());
    }

    #[test]
    fn repeated_enable_disable_cycles_restore_original_state_and_clear_guard() {
        let (root, mut service, state, _fail) = setup(false);

        for cycle in 0..50 {
            service
                .enable(&[format!("cycle-{cycle}.local"), "<local>".into()])
                .unwrap();
            assert_eq!(service.status().unwrap().state, SystemProxyState::Managed);
            service.disable().unwrap();
            assert_eq!(*state.lock().unwrap(), initial());
            assert!(!root.path().join("proxy-guard.json").exists());
        }
    }

    #[test]
    fn external_change_loses_ownership_without_restoring() {
        let (_root, mut service, state, _fail) = setup(false);
        service.enable(&["localhost".into()]).unwrap();
        state.lock().unwrap().proxy_server = Some("external:9000".into());

        assert!(matches!(
            service.disable(),
            Err(AppError::SystemProxyOwnershipLost)
        ));
        assert_eq!(
            state.lock().unwrap().proxy_server.as_deref(),
            Some("external:9000")
        );
        assert_eq!(
            service.repository.guard().unwrap().phase,
            ProxyGuardPhase::OwnershipLost
        );
    }

    #[test]
    fn failed_apply_rolls_back_and_clears_guard() {
        let (root, mut service, state, fail) = setup(false);
        *fail.lock().unwrap() = true;

        assert!(matches!(
            service.enable(&["localhost".into()]),
            Err(AppError::SystemProxyWriteFailed)
        ));
        assert_eq!(*state.lock().unwrap(), initial());
        assert!(!root.path().join("proxy-guard.json").exists());
    }

    #[test]
    fn lifecycle_restore_preserves_intent_until_core_is_healthy_again() {
        let (_root, mut service, state, _fail) = setup(false);
        service.enable(&["localhost".into()]).unwrap();

        let restored = service.restore_for_lifecycle(true).unwrap();
        assert_eq!(restored.state, SystemProxyState::Disabled);
        assert_eq!(*state.lock().unwrap(), initial());

        let reapplied = service.reenable_if_intended(&["localhost".into()]).unwrap();
        assert_eq!(reapplied.state, SystemProxyState::Managed);

        service.restore_for_lifecycle(false).unwrap();
        let remains_disabled = service.reenable_if_intended(&["localhost".into()]).unwrap();
        assert_eq!(remains_disabled.state, SystemProxyState::Disabled);
    }

    #[test]
    fn startup_recovers_residual_guard_without_carrying_session_intent() {
        let (root, mut service, state, fail) = setup(false);
        service.enable(&["localhost".into()]).unwrap();
        drop(service);
        let path = root.path().join("proxy-guard.json");
        let backend = FakeBackend {
            state: state.clone(),
            guard_path: None,
            checked_prepared: Arc::new(Mutex::new(false)),
            fail_next_write: fail,
        };
        let mut restarted = SystemProxyService::new(
            ProxyGuardRepository::load(path.clone()).unwrap(),
            Box::new(backend),
        );

        let status = restarted.recover_startup().unwrap();
        assert_eq!(status.state, SystemProxyState::Disabled);
        assert_eq!(*state.lock().unwrap(), initial());
        assert!(!path.exists());
        assert_eq!(
            restarted
                .reenable_if_intended(&["localhost".into()])
                .unwrap()
                .state,
            SystemProxyState::Disabled
        );
    }

    #[test]
    fn reconciliation_persists_external_ownership_loss() {
        let (_root, mut service, state, _fail) = setup(false);
        service.enable(&["localhost".into()]).unwrap();
        state.lock().unwrap().proxy_enable = false;

        let status = service.reconcile().unwrap();

        assert_eq!(status.state, SystemProxyState::OwnershipLost);
        assert_eq!(
            service.repository.guard().unwrap().phase,
            ProxyGuardPhase::OwnershipLost
        );
        assert!(!service.intended_enabled);
    }

    #[test]
    fn external_bypass_change_does_not_lose_ownership() {
        let (_root, mut service, state, _fail) = setup(false);
        service.enable(&["localhost".into()]).unwrap();
        state.lock().unwrap().proxy_override = Some("external.local".into());

        let status = service.reconcile().unwrap();

        assert_eq!(status.state, SystemProxyState::Managed);
        assert_eq!(
            service.repository.guard().unwrap().phase,
            ProxyGuardPhase::Applied
        );
        assert!(service.intended_enabled);

        let disabled = service.disable().unwrap();
        assert_eq!(disabled.state, SystemProxyState::Disabled);
        assert_eq!(*state.lock().unwrap(), initial());
    }
}

fn ownership_matches(current: &WindowsProxySnapshot, applied: &WindowsProxySnapshot) -> bool {
    current.proxy_enable == applied.proxy_enable
        && current.proxy_server == applied.proxy_server
        && current.auto_config_url == applied.auto_config_url
        && current.auto_detect == applied.auto_detect
}

impl SystemProxyService {
    pub(crate) fn intended_enabled(&self) -> bool {
        self.intended_enabled
    }

    pub(crate) fn new(
        repository: ProxyGuardRepository,
        backend: Box<dyn WindowsProxyBackend>,
    ) -> Self {
        Self {
            repository,
            backend,
            intended_enabled: false,
        }
    }

    pub(crate) fn status(&self) -> Result<SystemProxyStatus, AppError> {
        let current = self.backend.read()?;
        let state = if self.repository.is_corrupt() {
            SystemProxyState::GuardCorrupt
        } else if let Some(guard) = self.repository.guard() {
            match guard.phase {
                ProxyGuardPhase::OwnershipLost => SystemProxyState::OwnershipLost,
                ProxyGuardPhase::Applied if ownership_matches(&current, &guard.applied) => {
                    SystemProxyState::Managed
                }
                ProxyGuardPhase::Applied => SystemProxyState::OwnershipLost,
                ProxyGuardPhase::Prepared | ProxyGuardPhase::Restoring => {
                    SystemProxyState::RecoveryRequired
                }
            }
        } else if current.proxy_enable {
            SystemProxyState::Unmanaged
        } else {
            SystemProxyState::Disabled
        };
        Ok(SystemProxyStatus {
            state,
            enabled: current.proxy_enable,
        })
    }

    pub(crate) fn enable(&mut self, bypass: &[String]) -> Result<SystemProxyStatus, AppError> {
        if self.repository.is_corrupt() {
            return Err(AppError::SystemProxyGuardCorrupt);
        }
        if self.repository.guard().is_some() {
            let status = self.reconcile()?;
            match status.state {
                SystemProxyState::Managed => {
                    self.intended_enabled = true;
                    return Ok(status);
                }
                SystemProxyState::OwnershipLost => self.repository.clear()?,
                _ => return Err(AppError::SystemProxyRestoreFailed),
            }
        }
        let original = self.backend.read()?;
        let mut applied = original.clone();
        applied.proxy_enable = true;
        applied.proxy_server = Some(LOCAL_PROXY_SERVER.into());
        applied.proxy_override = Some(bypass.join(";"));
        let mut guard = ProxyGuard::prepared(original, applied.clone());
        self.repository.save(guard.clone())?;

        if let Err(error) = self.backend.write(&applied) {
            return self.rollback_failed_enable(&mut guard, error);
        }
        if let Err(error) = self.backend.refresh() {
            return self.rollback_failed_enable(&mut guard, error);
        }
        match self.backend.read() {
            Ok(current) if current == applied => {
                guard.set_phase(ProxyGuardPhase::Applied);
                self.repository.save(guard)?;
                self.intended_enabled = true;
                self.status()
            }
            Err(error) => self.rollback_failed_enable(&mut guard, error),
            Ok(_) => self.rollback_failed_enable(&mut guard, AppError::SystemProxyWriteFailed),
        }
    }

    pub(crate) fn disable(&mut self) -> Result<SystemProxyStatus, AppError> {
        self.intended_enabled = false;
        self.restore_guard(true)
    }

    pub(crate) fn restore_for_lifecycle(
        &mut self,
        preserve_intent: bool,
    ) -> Result<SystemProxyStatus, AppError> {
        if !preserve_intent {
            self.intended_enabled = false;
        }
        self.restore_guard(false)
    }

    pub(crate) fn recover_startup(&mut self) -> Result<SystemProxyStatus, AppError> {
        self.intended_enabled = false;
        self.restore_guard(false)
    }

    pub(crate) fn reenable_if_intended(
        &mut self,
        bypass: &[String],
    ) -> Result<SystemProxyStatus, AppError> {
        if self.intended_enabled {
            self.enable(bypass)
        } else {
            self.status()
        }
    }

    pub(crate) fn reconcile(&mut self) -> Result<SystemProxyStatus, AppError> {
        if self.repository.is_corrupt() {
            return self.status();
        }
        let current = self.backend.read()?;
        if let Some(mut guard) = self.repository.guard().cloned() {
            if guard.phase == ProxyGuardPhase::Applied
                && !ownership_matches(&current, &guard.applied)
            {
                guard.set_phase(ProxyGuardPhase::OwnershipLost);
                self.repository.save(guard)?;
                self.intended_enabled = false;
            }
        }
        self.status()
    }

    fn restore_guard(
        &mut self,
        ownership_lost_is_error: bool,
    ) -> Result<SystemProxyStatus, AppError> {
        if self.repository.is_corrupt() {
            return Err(AppError::SystemProxyGuardCorrupt);
        }
        let Some(mut guard) = self.repository.guard().cloned() else {
            return self.status();
        };
        let current = self.backend.read()?;
        if matches!(
            guard.phase,
            ProxyGuardPhase::Prepared | ProxyGuardPhase::Restoring
        ) && current == guard.original
        {
            self.repository.clear()?;
            return self.status();
        }
        if guard.phase == ProxyGuardPhase::OwnershipLost {
            return if ownership_lost_is_error {
                Err(AppError::SystemProxyOwnershipLost)
            } else {
                self.status()
            };
        }
        if !ownership_matches(&current, &guard.applied) {
            guard.set_phase(ProxyGuardPhase::OwnershipLost);
            self.repository.save(guard)?;
            self.intended_enabled = false;
            return if ownership_lost_is_error {
                Err(AppError::SystemProxyOwnershipLost)
            } else {
                self.status()
            };
        }
        guard.set_phase(ProxyGuardPhase::Restoring);
        self.repository.save(guard.clone())?;
        self.backend
            .write(&guard.original)
            .map_err(|_| AppError::SystemProxyRestoreFailed)?;
        self.backend
            .refresh()
            .map_err(|_| AppError::SystemProxyRestoreFailed)?;
        if self.backend.read()? != guard.original {
            return Err(AppError::SystemProxyRestoreFailed);
        }
        self.repository.clear()?;
        self.status()
    }

    pub(crate) fn update_bypass(
        &mut self,
        bypass: &[String],
    ) -> Result<SystemProxyStatus, AppError> {
        let mut guard = self
            .repository
            .guard()
            .cloned()
            .ok_or(AppError::SystemProxyOwnershipLost)?;
        let current = self.backend.read()?;
        if !ownership_matches(&current, &guard.applied) {
            guard.set_phase(ProxyGuardPhase::OwnershipLost);
            self.repository.save(guard)?;
            return Err(AppError::SystemProxyOwnershipLost);
        }
        let previous = current;
        let mut applied = guard.applied.clone();
        applied.proxy_override = Some(bypass.join(";"));
        if let Err(error) = self.backend.write(&applied) {
            return self.rollback_bypass_update(&previous, error);
        }
        if let Err(error) = self.backend.refresh() {
            return self.rollback_bypass_update(&previous, error);
        }
        match self.backend.read() {
            Ok(current) if current == applied => {}
            Err(error) => return self.rollback_bypass_update(&previous, error),
            Ok(_) => {
                return self.rollback_bypass_update(&previous, AppError::SystemProxyWriteFailed)
            }
        }
        guard.set_applied(applied);
        if let Err(error) = self.repository.save(guard) {
            return self.rollback_bypass_update(&previous, error);
        }
        self.status()
    }

    fn rollback_bypass_update(
        &self,
        previous: &crate::system_proxy::WindowsProxySnapshot,
        apply_error: AppError,
    ) -> Result<SystemProxyStatus, AppError> {
        if self.backend.write(previous).is_err()
            || self.backend.refresh().is_err()
            || self
                .backend
                .read()
                .map(|current| current != *previous)
                .unwrap_or(true)
        {
            return Err(AppError::SystemProxyRestoreFailed);
        }
        Err(apply_error)
    }

    fn rollback_failed_enable(
        &mut self,
        guard: &mut ProxyGuard,
        apply_error: AppError,
    ) -> Result<SystemProxyStatus, AppError> {
        guard.set_phase(ProxyGuardPhase::Restoring);
        self.repository.save(guard.clone())?;
        if self.backend.write(&guard.original).is_err()
            || self.backend.refresh().is_err()
            || self
                .backend
                .read()
                .map(|value| value != guard.original)
                .unwrap_or(true)
        {
            return Err(AppError::SystemProxyRestoreFailed);
        }
        self.repository.clear()?;
        Err(apply_error)
    }
}
