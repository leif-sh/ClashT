use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::Mutex,
    time::Duration,
};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_shell::process::CommandEvent;

use crate::{
    core::{adapter::RuntimeCoreAdapter, process::CoreProcess, MihomoAdapter},
    error::AppError,
    logging::StructuredLogService,
    monitoring::MonitoringSupervisor,
    profile::ProfileService,
    proxy::{replay_selections, DelayJobRegistry, ProxyGroup, SelectionRepository},
    recovery::{RecoveryHistoryRepository, RecoveryOutcome},
    runtime::{NetworkSettingsRepository, RuntimeCoordinator},
    system_proxy::{emit_status, SystemProxyService},
};

const CORE_STATUS_CHANGED: &str = "core://status-changed";
const MAX_RECOVERY_ATTEMPTS: u8 = 3;
const MAX_LOG_SIZE: u64 = 5 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CorePhase {
    #[default]
    Stopped,
    Starting,
    Running,
    Stopping,
    Error,
}

impl std::fmt::Display for CorePhase {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let value = match self {
            Self::Stopped => "stopped",
            Self::Starting => "starting",
            Self::Running => "running",
            Self::Stopping => "stopping",
            Self::Error => "error",
        };
        formatter.write_str(value)
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
pub struct CoreStatus {
    pub phase: CorePhase,
    pub last_error: Option<String>,
    pub restart_attempts: u8,
}

pub struct CoreManager {
    status: CoreStatus,
    runtime_dir: PathBuf,
    active_config_path: PathBuf,
    log_path: PathBuf,
    secret: String,
    process: Option<CoreProcess>,
}

impl CoreManager {
    pub fn new(
        runtime_dir: PathBuf,
        active_config_path: PathBuf,
        log_path: PathBuf,
        secret: String,
    ) -> Self {
        Self {
            status: CoreStatus::default(),
            runtime_dir,
            active_config_path,
            log_path,
            secret,
            process: None,
        }
    }

    pub fn status(&self) -> CoreStatus {
        self.status.clone()
    }

    pub(crate) fn is_running(&self) -> bool {
        self.status.phase == CorePhase::Running && self.process.is_some()
    }

    pub(crate) fn proxy_groups(&self) -> Result<Vec<ProxyGroup>, AppError> {
        if !self.is_running() {
            return Err(AppError::CoreNotRunning);
        }
        MihomoAdapter::from_config(&self.active_config_path, &self.secret)?.proxy_groups()
    }

    pub(crate) fn select_proxy(&self, group: &str, node: &str) -> Result<(), AppError> {
        if !self.is_running() {
            return Err(AppError::CoreNotRunning);
        }
        MihomoAdapter::from_config(&self.active_config_path, &self.secret)?
            .select_proxy(group, node)
    }

    pub(crate) fn delay_adapter(&self) -> Result<MihomoAdapter, AppError> {
        if !self.is_running() {
            return Err(AppError::CoreNotRunning);
        }
        MihomoAdapter::from_config(&self.active_config_path, &self.secret)
    }

    pub(crate) fn monitoring_adapter(&self) -> Result<MihomoAdapter, AppError> {
        self.delay_adapter()
    }

    pub fn start(&mut self, app: &AppHandle, reset_attempts: bool) -> Result<CoreStatus, AppError> {
        if matches!(self.status.phase, CorePhase::Starting | CorePhase::Running) {
            return Err(AppError::InvalidTransition {
                from: self.status.phase.to_string(),
                to: CorePhase::Starting.to_string(),
            });
        }

        self.ensure_active_config()?;
        if reset_attempts {
            self.status.restart_attempts = 0;
        }
        self.transition(CorePhase::Starting)?;
        let (process, receiver) = match CoreProcess::spawn(
            app,
            &self.runtime_dir,
            &self.active_config_path,
            &self.secret,
        ) {
            Ok(result) => result,
            Err(error) => {
                self.record_error(error.to_string());
                return Err(error);
            }
        };
        let pid = process.pid();
        self.process = Some(process);

        if let Err(error) = self
            .process
            .as_ref()
            .expect("core process was just stored")
            .wait_until_healthy(Duration::from_secs(5))
        {
            if let Some(process) = self.process.take() {
                let _ = process.kill();
            }
            self.record_error(error.to_string());
            return Err(error);
        }

        self.transition(CorePhase::Running)?;
        monitor_process(
            app.clone(),
            receiver,
            pid,
            self.log_path.clone(),
            self.secret.clone(),
        );
        Ok(self.status())
    }

    pub fn stop(&mut self) -> Result<CoreStatus, AppError> {
        match self.status.phase {
            CorePhase::Stopped => Err(AppError::CoreAlreadyStopped),
            CorePhase::Stopping => Err(AppError::InvalidTransition {
                from: self.status.phase.to_string(),
                to: CorePhase::Stopped.to_string(),
            }),
            CorePhase::Starting | CorePhase::Running => {
                self.transition(CorePhase::Stopping)?;
                if let Some(process) = self.process.take() {
                    process.kill()?;
                }
                self.transition(CorePhase::Stopped)
            }
            CorePhase::Error => self.transition(CorePhase::Stopped),
        }
    }

    pub fn restart(
        &mut self,
        app: &AppHandle,
        reset_attempts: bool,
    ) -> Result<CoreStatus, AppError> {
        if self.status.phase != CorePhase::Stopped {
            self.stop()?;
        }
        self.start(app, reset_attempts)
    }

    #[allow(dead_code)]
    pub fn test_config(&self, app: &AppHandle, path: &Path) -> Result<(), AppError> {
        MihomoAdapter::test_config(app, &self.runtime_dir, path)
    }

    pub fn reload_active_config(&self) -> Result<(), AppError> {
        let process = self.process.as_ref().ok_or(AppError::CoreReloadFailed)?;
        process.reload_config(&self.active_config_path)?;
        process.wait_until_healthy(Duration::from_secs(3))
    }

    pub(crate) fn mark_config_error(&mut self) {
        self.record_error("active profile rollback failed".to_string());
    }

    fn ensure_active_config(&self) -> Result<(), AppError> {
        MihomoAdapter::from_config(&self.active_config_path, &self.secret).map(|_| ())
    }

    pub fn transition(&mut self, target: CorePhase) -> Result<CoreStatus, AppError> {
        if !self.status.phase.can_transition_to(target) {
            return Err(AppError::InvalidTransition {
                from: self.status.phase.to_string(),
                to: target.to_string(),
            });
        }

        self.status.phase = target;
        self.status.last_error =
            (target == CorePhase::Error).then(|| "simulated core failure".to_string());
        Ok(self.status())
    }

    fn record_error(&mut self, message: String) {
        self.status.phase = CorePhase::Error;
        self.status.last_error = Some(message);
    }

    fn handle_termination(
        &mut self,
        pid: u32,
        code: Option<i32>,
    ) -> Option<(CoreStatus, Option<u8>)> {
        if self
            .process
            .as_ref()
            .is_none_or(|process| process.pid() != pid)
        {
            return None;
        }
        self.process = None;

        if matches!(self.status.phase, CorePhase::Starting | CorePhase::Running) {
            self.record_error(format!("mihomo exited unexpectedly with code {code:?}"));
            let retry = self.next_recovery_attempt();
            Some((self.status(), retry))
        } else {
            None
        }
    }

    fn next_recovery_attempt(&mut self) -> Option<u8> {
        if self.status.restart_attempts >= MAX_RECOVERY_ATTEMPTS {
            None
        } else {
            self.status.restart_attempts += 1;
            Some(self.status.restart_attempts)
        }
    }
}

fn monitor_process(
    app: AppHandle,
    mut receiver: tauri::async_runtime::Receiver<CommandEvent>,
    pid: u32,
    log_path: PathBuf,
    secret: String,
) {
    tauri::async_runtime::spawn(async move {
        while let Some(event) = receiver.recv().await {
            match event {
                CommandEvent::Stdout(line) => append_core_log(&log_path, "stdout", &line, &secret),
                CommandEvent::Stderr(line) => append_core_log(&log_path, "stderr", &line, &secret),
                CommandEvent::Error(message) => {
                    append_core_log(&log_path, "error", message.as_bytes(), &secret);
                }
                CommandEvent::Terminated(payload) => {
                    let (outcome, proxy_status) = (|| {
                        let coordinator = app.state::<Mutex<RuntimeCoordinator>>();
                        let _coordinator = coordinator.lock().ok()?;
                        let outcome =
                            app.state::<Mutex<CoreManager>>().lock().ok().and_then(
                                |mut manager| manager.handle_termination(pid, payload.code),
                            );
                        let proxy_status = if outcome.is_some() {
                            app.state::<Mutex<SystemProxyService>>()
                                .lock()
                                .ok()
                                .and_then(|mut service| {
                                    service
                                        .restore_for_lifecycle(true)
                                        .or_else(|_| service.status())
                                        .ok()
                                })
                        } else {
                            None
                        };
                        Some((outcome, proxy_status))
                    })()
                    .unwrap_or((None, None));
                    if let Some((status, retry)) = outcome {
                        app.state::<MonitoringSupervisor>().mark_unavailable(&app);
                        let recovery_id = app
                            .state::<Mutex<RecoveryHistoryRepository>>()
                            .lock()
                            .ok()
                            .and_then(|mut history| history.record_crash(payload.code).ok());
                        app.state::<StructuredLogService>().write(
                            "error",
                            "core_exit",
                            "unexpected",
                            retry,
                            payload.code,
                        );
                        if let Ok(mut jobs) = app.state::<Mutex<DelayJobRegistry>>().lock() {
                            jobs.cancel_all();
                        }
                        let _ = app.emit(CORE_STATUS_CHANGED, status);
                        if let Some(proxy_status) = proxy_status {
                            let _ = emit_status(&app, &proxy_status);
                        }
                        if let Some(attempt) = retry {
                            schedule_recovery(app.clone(), attempt, recovery_id);
                        } else if let Some(id) = recovery_id {
                            let _ = app.state::<Mutex<RecoveryHistoryRepository>>().lock().map(
                                |mut history| history.update(id, 0, RecoveryOutcome::Exhausted),
                            );
                        }
                    }
                    break;
                }
                _ => {}
            }
        }
    });
}

fn schedule_recovery(app: AppHandle, mut attempt: u8, recovery_id: Option<uuid::Uuid>) {
    tauri::async_runtime::spawn_blocking(move || loop {
        std::thread::sleep(Duration::from_secs(u64::from(attempt)));
        let result = (|| {
            let coordinator = app.state::<Mutex<RuntimeCoordinator>>();
            let _coordinator = coordinator.lock().map_err(|_| AppError::StateUnavailable)?;
            let network_settings = app
                .state::<Mutex<NetworkSettingsRepository>>()
                .lock()
                .map_err(|_| AppError::StateUnavailable)?
                .get();
            let selections = app.state::<Mutex<SelectionRepository>>();
            let profiles = app.state::<Mutex<ProfileService>>();
            let manager = app.state::<Mutex<CoreManager>>();
            let mut selections = selections.lock().map_err(|_| AppError::StateUnavailable)?;
            let profiles = profiles.lock().map_err(|_| AppError::StateUnavailable)?;
            let mut manager = manager.lock().map_err(|_| AppError::StateUnavailable)?;
            let status = manager.start(&app, false)?;
            if let Some(profile_id) = profiles.active_profile_id() {
                replay_selections(&manager, &mut selections, profile_id);
            }
            let proxy_status = {
                let service_state = app.state::<Mutex<SystemProxyService>>();
                let mut service = service_state
                    .lock()
                    .map_err(|_| AppError::StateUnavailable)?;
                service
                    .reenable_if_intended(&network_settings.bypass)
                    .or_else(|_| service.status())?
            };
            Ok::<_, AppError>((status, proxy_status))
        })();

        if let Ok(manager) = app.state::<Mutex<CoreManager>>().lock() {
            let _ = app.emit(CORE_STATUS_CHANGED, manager.status());
            let _ = app.emit("proxy://catalog-changed", ());
        }
        if let Ok((_, proxy_status)) = &result {
            let _ = emit_status(&app, proxy_status);
            if let Ok(manager) = app.state::<Mutex<CoreManager>>().lock() {
                if let Ok(adapter) = manager.monitoring_adapter() {
                    let monitoring = app.state::<MonitoringSupervisor>();
                    monitoring.mark_unavailable(&app);
                    let _ = monitoring.resume(app.clone(), adapter);
                }
            }
        }
        match result {
            Ok(_) => {
                if let Some(id) = recovery_id {
                    let _ = app
                        .state::<Mutex<RecoveryHistoryRepository>>()
                        .lock()
                        .map(|mut history| history.update(id, attempt, RecoveryOutcome::Recovered));
                }
                app.state::<StructuredLogService>().write(
                    "info",
                    "core_recovery",
                    "succeeded",
                    Some(attempt),
                    None,
                );
                break;
            }
            Err(error) if !should_retry_recovery(&error) => {
                if let Some(id) = recovery_id {
                    let _ = app
                        .state::<Mutex<RecoveryHistoryRepository>>()
                        .lock()
                        .map(|mut history| history.update(id, attempt, RecoveryOutcome::Blocked));
                }
                app.state::<StructuredLogService>().write(
                    "error",
                    "core_recovery",
                    "failed",
                    Some(attempt),
                    None,
                );
                break;
            }
            Err(_) => {}
        }

        let next = app
            .state::<Mutex<CoreManager>>()
            .lock()
            .ok()
            .and_then(|mut manager| manager.next_recovery_attempt());
        match next {
            Some(next_attempt) => attempt = next_attempt,
            None => {
                if let Some(id) = recovery_id {
                    let _ = app
                        .state::<Mutex<RecoveryHistoryRepository>>()
                        .lock()
                        .map(|mut history| history.update(id, attempt, RecoveryOutcome::Exhausted));
                }
                app.state::<StructuredLogService>().write(
                    "error",
                    "core_recovery",
                    "exhausted",
                    Some(attempt),
                    None,
                );
                break;
            }
        }
    });
}

fn should_retry_recovery(error: &AppError) -> bool {
    !matches!(
        error,
        AppError::ProfileRequired | AppError::InvalidRuntimeConfig | AppError::CoreConfigTestFailed
    )
}

fn append_core_log(path: &Path, stream: &str, bytes: &[u8], secret: &str) {
    let result = (|| -> std::io::Result<()> {
        if fs::metadata(path).is_ok_and(|metadata| metadata.len() >= MAX_LOG_SIZE) {
            let rotated = path.with_extension("log.1");
            if rotated.exists() {
                fs::remove_file(&rotated)?;
            }
            fs::rename(path, rotated)?;
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut file = OpenOptions::new().create(true).append(true).open(path)?;
        let line = String::from_utf8_lossy(bytes).replace(secret, "[REDACTED]");
        writeln!(file, "[{stream}] {line}")?;
        Ok(())
    })();
    let _ = result;
}

impl CorePhase {
    fn can_transition_to(self, target: Self) -> bool {
        matches!(
            (self, target),
            (Self::Stopped, Self::Starting | Self::Error)
                | (Self::Starting, Self::Running | Self::Stopped | Self::Error)
                | (Self::Running, Self::Stopping | Self::Error)
                | (Self::Stopping, Self::Stopped | Self::Error)
                | (Self::Error, Self::Stopped | Self::Starting)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{append_core_log, should_retry_recovery, CoreManager, CorePhase};
    use crate::error::AppError;
    use std::{
        fs,
        path::PathBuf,
        time::{SystemTime, UNIX_EPOCH},
    };

    fn manager() -> CoreManager {
        CoreManager::new(
            PathBuf::from("runtime"),
            PathBuf::from("runtime/active.yaml"),
            PathBuf::from("logs/mihomo.log"),
            "secret".to_string(),
        )
    }

    #[test]
    fn follows_the_normal_lifecycle() {
        let mut manager = manager();
        assert_eq!(
            manager.transition(CorePhase::Starting).unwrap().phase,
            CorePhase::Starting
        );
        assert_eq!(
            manager.transition(CorePhase::Running).unwrap().phase,
            CorePhase::Running
        );
        assert_eq!(
            manager.transition(CorePhase::Stopping).unwrap().phase,
            CorePhase::Stopping
        );
        assert_eq!(
            manager.transition(CorePhase::Stopped).unwrap().phase,
            CorePhase::Stopped
        );
    }

    #[test]
    fn rejects_invalid_transitions_without_changing_state() {
        let mut manager = manager();
        let error = manager.transition(CorePhase::Running).unwrap_err();
        assert_eq!(
            error.to_string(),
            "invalid core transition: stopped -> running"
        );
        assert_eq!(manager.status().phase, CorePhase::Stopped);
    }

    #[test]
    fn records_and_clears_simulated_errors() {
        let mut manager = manager();
        let failed = manager.transition(CorePhase::Error).unwrap();
        assert_eq!(failed.last_error.as_deref(), Some("simulated core failure"));
        let recovered = manager.transition(CorePhase::Stopped).unwrap();
        assert_eq!(recovered.last_error, None);
    }

    #[test]
    fn redacts_controller_secret_from_core_logs() {
        let root = std::env::temp_dir().join(format!(
            "clasht-log-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let path = root.join("mihomo.log");
        append_core_log(&path, "stderr", b"secret=private-value", "private-value");
        let contents = fs::read_to_string(&path).unwrap();
        assert!(!contents.contains("private-value"));
        assert!(contents.contains("[REDACTED]"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn missing_profile_does_not_enter_recovery() {
        assert!(!should_retry_recovery(&AppError::ProfileRequired));
        assert!(should_retry_recovery(&AppError::CoreLaunchFailed));
    }

    #[test]
    fn missing_profile_keeps_the_core_stopped() {
        let manager = manager();

        let error = manager.ensure_active_config().unwrap_err();

        assert!(matches!(error, AppError::ProfileRequired));
        assert_eq!(manager.status().phase, CorePhase::Stopped);
        assert_eq!(manager.status().restart_attempts, 0);
    }
}
