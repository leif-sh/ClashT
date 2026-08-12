use serde::Serialize;
use tauri_plugin_autostart::AutoLaunchManager;

use crate::error::AppError;

pub(crate) const AUTOSTART_ARGUMENT: &str = "--clasht-autostart";

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub(crate) struct AutostartStatus {
    pub(crate) enabled: bool,
}

trait AutostartBackend {
    fn enable(&self) -> Result<(), ()>;
    fn disable(&self) -> Result<(), ()>;
    fn is_enabled(&self) -> Result<bool, ()>;
}

impl AutostartBackend for AutoLaunchManager {
    fn enable(&self) -> Result<(), ()> {
        AutoLaunchManager::enable(self).map_err(|_| ())
    }

    fn disable(&self) -> Result<(), ()> {
        AutoLaunchManager::disable(self).map_err(|_| ())
    }

    fn is_enabled(&self) -> Result<bool, ()> {
        AutoLaunchManager::is_enabled(self).map_err(|_| ())
    }
}

pub(crate) fn get_status(manager: &AutoLaunchManager) -> Result<AutostartStatus, AppError> {
    get_status_from(manager)
}

pub(crate) fn set_enabled(
    manager: &AutoLaunchManager,
    enabled: bool,
) -> Result<AutostartStatus, AppError> {
    set_enabled_on(manager, enabled)
}

fn get_status_from(backend: &impl AutostartBackend) -> Result<AutostartStatus, AppError> {
    backend
        .is_enabled()
        .map(|enabled| AutostartStatus { enabled })
        .map_err(|_| AppError::AutostartUnavailable)
}

fn set_enabled_on(
    backend: &impl AutostartBackend,
    enabled: bool,
) -> Result<AutostartStatus, AppError> {
    let current = backend
        .is_enabled()
        .map_err(|_| AppError::AutostartUnavailable)?;
    if current != enabled {
        if enabled {
            backend.enable()
        } else {
            backend.disable()
        }
        .map_err(|_| AppError::AutostartUpdateFailed)?;
    }

    let status = get_status_from(backend).map_err(|_| AppError::AutostartUpdateFailed)?;
    if status.enabled == enabled {
        Ok(status)
    } else {
        Err(AppError::AutostartUpdateFailed)
    }
}

pub(crate) fn should_show_main_window(arguments: &[String]) -> bool {
    let from_autostart = arguments
        .iter()
        .any(|argument| argument == AUTOSTART_ARGUMENT);
    let has_deep_link = arguments
        .iter()
        .any(|argument| argument.starts_with("clasht://") || argument.starts_with("clash://"));
    !from_autostart || has_deep_link
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::{set_enabled_on, should_show_main_window, AutostartBackend};
    use crate::error::AppError;

    struct FakeBackend {
        enabled: Cell<bool>,
        query_fails: Cell<bool>,
        update_fails: Cell<bool>,
        ignore_updates: Cell<bool>,
        enable_calls: Cell<u32>,
        disable_calls: Cell<u32>,
    }

    impl FakeBackend {
        fn new(enabled: bool) -> Self {
            Self {
                enabled: Cell::new(enabled),
                query_fails: Cell::new(false),
                update_fails: Cell::new(false),
                ignore_updates: Cell::new(false),
                enable_calls: Cell::new(0),
                disable_calls: Cell::new(0),
            }
        }
    }

    impl AutostartBackend for FakeBackend {
        fn enable(&self) -> Result<(), ()> {
            self.enable_calls.set(self.enable_calls.get() + 1);
            if self.update_fails.get() {
                return Err(());
            }
            if !self.ignore_updates.get() {
                self.enabled.set(true);
            }
            Ok(())
        }

        fn disable(&self) -> Result<(), ()> {
            self.disable_calls.set(self.disable_calls.get() + 1);
            if self.update_fails.get() {
                return Err(());
            }
            if !self.ignore_updates.get() {
                self.enabled.set(false);
            }
            Ok(())
        }

        fn is_enabled(&self) -> Result<bool, ()> {
            if self.query_fails.get() {
                Err(())
            } else {
                Ok(self.enabled.get())
            }
        }
    }

    #[test]
    fn startup_visibility_distinguishes_manual_autostart_and_deep_links() {
        assert!(should_show_main_window(&[]));
        assert!(!should_show_main_window(&["--clasht-autostart".into()]));
        assert!(!should_show_main_window(&[
            "C:\\Program Files\\clashT\\clasht.exe".into(),
            "--clasht-autostart".into(),
        ]));
        assert!(should_show_main_window(&[
            "--clasht-autostart".into(),
            "clasht://install-config?url=https%3A%2F%2Fexample.com".into(),
        ]));
    }

    #[test]
    fn enabling_and_disabling_are_verified_and_idempotent() {
        let backend = FakeBackend::new(false);
        assert!(set_enabled_on(&backend, true).unwrap().enabled);
        assert_eq!(backend.enable_calls.get(), 1);

        assert!(set_enabled_on(&backend, true).unwrap().enabled);
        assert_eq!(backend.enable_calls.get(), 1);

        assert!(!set_enabled_on(&backend, false).unwrap().enabled);
        assert_eq!(backend.disable_calls.get(), 1);
    }

    #[test]
    fn distinguishes_query_update_and_verification_failures() {
        let backend = FakeBackend::new(false);
        backend.query_fails.set(true);
        assert!(matches!(
            set_enabled_on(&backend, true),
            Err(AppError::AutostartUnavailable)
        ));

        backend.query_fails.set(false);
        backend.update_fails.set(true);
        assert!(matches!(
            set_enabled_on(&backend, true),
            Err(AppError::AutostartUpdateFailed)
        ));

        backend.update_fails.set(false);
        backend.ignore_updates.set(true);
        assert!(matches!(
            set_enabled_on(&backend, true),
            Err(AppError::AutostartUpdateFailed)
        ));
    }
}
