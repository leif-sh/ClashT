use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::Mutex,
    time::Duration,
};

use clasht_tun_protocol::{ServicePhase, ServiceStatus, StopReason};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_shell::process::CommandEvent;
use uuid::Uuid;

use crate::{
    core::{process::CoreProcess, MihomoAdapter},
    error::AppError,
    logging::StructuredLogService,
    monitoring::MonitoringSupervisor,
    profile::ProfileService,
    proxy::{
        cancel_speed_tests_from_app, replay_selections, DelayJobRegistry, ProxyGroup,
        SelectionRepository,
    },
    recovery::{RecoveryHistoryRepository, RecoveryOutcome},
    runtime::{NetworkSettingsRepository, RuntimeCoordinator},
    system_proxy::{emit_status, SystemProxyService},
    tun::{TunServiceClient, TunServiceControl},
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
    pub owner: CoreOwner,
    pub last_error: Option<String>,
    pub restart_attempts: u8,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CoreOwner {
    #[default]
    Local,
    Service,
}

pub struct CoreManager {
    status: CoreStatus,
    runtime_dir: PathBuf,
    active_config_path: PathBuf,
    log_path: PathBuf,
    secret: String,
    process: Option<CoreProcess>,
    service: Box<dyn TunServiceControl>,
    service_lease: Option<Uuid>,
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
            service: Box::new(
                TunServiceClient::current_machine()
                    .unwrap_or_else(|_| TunServiceClient::unavailable()),
            ),
            service_lease: None,
        }
    }

    #[allow(dead_code)] // Production injection is consumed by the following transition task.
    pub(crate) fn with_service(
        runtime_dir: PathBuf,
        active_config_path: PathBuf,
        log_path: PathBuf,
        secret: String,
        service: Box<dyn TunServiceControl>,
    ) -> Self {
        Self {
            status: CoreStatus::default(),
            runtime_dir,
            active_config_path,
            log_path,
            secret,
            process: None,
            service,
            service_lease: None,
        }
    }

    pub fn status(&self) -> CoreStatus {
        self.status.clone()
    }

    pub(crate) fn is_running(&self) -> bool {
        self.status.phase == CorePhase::Running
            && match self.status.owner {
                CoreOwner::Local => self.process.is_some(),
                CoreOwner::Service => self.process.is_none() && self.service_lease.is_some(),
            }
    }

    pub(crate) fn owner(&self) -> CoreOwner {
        self.status.owner
    }

    #[allow(dead_code)] // Only the TUN transition orchestrator may change ownership.
    pub(crate) fn set_owner(&mut self, owner: CoreOwner) -> Result<CoreStatus, AppError> {
        if self.status.owner == owner {
            return Ok(self.status());
        }
        if self.status.phase != CorePhase::Stopped || self.process.is_some() {
            return Err(AppError::CoreOwnerConflict);
        }
        if owner == CoreOwner::Service {
            let status = self.service.get_status()?;
            if status.phase != ServicePhase::Stopped || status.active_lease.is_some() {
                return Err(AppError::CoreOwnerConflict);
            }
        } else if self.service_lease.is_some() {
            return Err(AppError::CoreOwnerConflict);
        }
        self.status.owner = owner;
        Ok(self.status())
    }

    pub(crate) fn adopt_or_prepare_service_owner(&mut self) -> Result<bool, AppError> {
        if self.status.owner != CoreOwner::Local
            || self.status.phase != CorePhase::Stopped
            || self.process.is_some()
            || self.service_lease.is_some()
        {
            return Err(AppError::CoreOwnerConflict);
        }
        let status = self.service.get_status()?;
        match status {
            ServiceStatus {
                phase: ServicePhase::Running,
                active_lease: Some(lease),
                ..
            } => {
                self.status.owner = CoreOwner::Service;
                self.status.phase = CorePhase::Running;
                self.status.last_error = None;
                self.service_lease = Some(lease);
                Ok(true)
            }
            ServiceStatus {
                phase: ServicePhase::Stopped,
                active_lease: None,
                ..
            } => {
                self.status.owner = CoreOwner::Service;
                Ok(false)
            }
            _ => Err(AppError::TunRecoveryRequired),
        }
    }

    pub(crate) fn tun_service_status(&mut self) -> Result<ServiceStatus, AppError> {
        self.service.get_status()
    }

    pub(crate) fn install_tun_routing_bundle(
        &mut self,
        bundle: &[u8],
        version: &str,
        manifest_signature: &str,
        allow_downgrade: bool,
    ) -> Result<ServiceStatus, AppError> {
        let status = self.service.get_status()?;
        if status.phase != ServicePhase::Stopped || status.active_lease.is_some() {
            return Err(AppError::TunTransitionInProgress);
        }
        self.service
            .install_routing_bundle(bundle, version, manifest_signature, allow_downgrade)
    }

    pub(crate) fn repair_tun_network_state(&mut self) -> Result<CoreStatus, AppError> {
        if self.status.owner == CoreOwner::Local && self.status.phase == CorePhase::Stopped {
            return Ok(self.status());
        }
        if self.status.owner != CoreOwner::Service {
            return Err(AppError::CoreOwnerConflict);
        }
        let status = self.service.repair_network_state()?;
        if status.phase != ServicePhase::Stopped || status.active_lease.is_some() {
            return Err(AppError::TunRecoveryRequired);
        }
        self.process = None;
        self.service_lease = None;
        self.status.phase = CorePhase::Stopped;
        self.status.last_error = None;
        Ok(self.status())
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

    pub(crate) fn dns_adapter(&self) -> Result<MihomoAdapter, AppError> {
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
        if self.status.owner == CoreOwner::Service {
            return self.start_service();
        }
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
                if self.status.owner == CoreOwner::Service {
                    return self.stop_service(StopReason::User);
                }
                if let Some(process) = self.process.take() {
                    process.kill()?;
                }
                self.transition(CorePhase::Stopped)
            }
            CorePhase::Error if self.status.owner == CoreOwner::Service => {
                self.stop_service(StopReason::User)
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

    pub(crate) fn test_config_in_runtime(
        &self,
        app: &AppHandle,
        runtime_dir: &Path,
        path: &Path,
    ) -> Result<(), AppError> {
        MihomoAdapter::test_config(app, runtime_dir, path)
    }

    pub fn reload_active_config(&mut self) -> Result<(), AppError> {
        if self.status.owner == CoreOwner::Service {
            return match self.service.reload(&self.active_config_path) {
                Ok(status)
                    if status.phase == ServicePhase::Running
                        && status.active_lease.is_some()
                        && status.active_lease == self.service_lease =>
                {
                    Ok(())
                }
                Ok(_) => Err(AppError::TunServiceRejected),
                Err(error) => Err(error),
            };
        }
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

    fn start_service(&mut self) -> Result<CoreStatus, AppError> {
        match self.service.start(&self.active_config_path) {
            Ok(status)
                if status.phase == ServicePhase::Running && status.active_lease.is_some() =>
            {
                self.service_lease = status.active_lease;
                self.transition(CorePhase::Running)
            }
            Ok(_) => {
                self.record_error(AppError::TunServiceRejected.to_string());
                Err(AppError::TunServiceRejected)
            }
            Err(error) => {
                self.record_error(error.to_string());
                Err(error)
            }
        }
    }

    fn stop_service(&mut self, reason: StopReason) -> Result<CoreStatus, AppError> {
        match self.service.stop(reason) {
            Ok(status)
                if status.phase == ServicePhase::Stopped && status.active_lease.is_none() =>
            {
                self.service_lease = None;
                self.transition(CorePhase::Stopped)
            }
            Ok(_) => {
                self.record_error(AppError::TunServiceRejected.to_string());
                Err(AppError::TunServiceRejected)
            }
            Err(error) => {
                self.record_error(error.to_string());
                Err(error)
            }
        }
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
                        let _ = cancel_speed_tests_from_app(&app);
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
        AppError::ProfileRequired
            | AppError::InvalidRuntimeConfig
            | AppError::FollowProfileRulesRequired
            | AppError::CoreConfigTestFailed(_)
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
    use super::{append_core_log, should_retry_recovery, CoreManager, CoreOwner, CorePhase};
    use crate::{
        error::AppError,
        profile::{rollback_runtime, ActiveConfigTransaction},
        tun::TunServiceControl,
    };
    use clasht_tun_protocol::{ServicePhase, ServiceStatus, StopReason, PROTOCOL_VERSION};
    use std::{
        fs,
        path::PathBuf,
        sync::{Arc, Mutex},
        time::{SystemTime, UNIX_EPOCH},
    };
    use uuid::Uuid;

    fn manager() -> CoreManager {
        CoreManager::new(
            PathBuf::from("runtime"),
            PathBuf::from("runtime/active.yaml"),
            PathBuf::from("logs/mihomo.log"),
            "secret".to_string(),
        )
    }

    struct FakeService {
        actions: Arc<Mutex<Vec<&'static str>>>,
        fail_start: bool,
        reload_failures: usize,
        omit_start_lease: bool,
        retain_stop_lease: bool,
        initial_running: bool,
    }

    impl FakeService {
        fn status(phase: ServicePhase) -> ServiceStatus {
            let active_lease =
                matches!(phase, ServicePhase::Running | ServicePhase::Reloading).then(Uuid::nil);
            ServiceStatus {
                protocol_version: PROTOCOL_VERSION,
                service_version: "0.1.0-1".into(),
                core_version: "1.19.30".into(),
                routing_assets_version: "2026-08-06.0728".into(),
                phase,
                active_lease,
                recovery_attempts: 0,
            }
        }
    }

    impl TunServiceControl for FakeService {
        fn get_status(&mut self) -> Result<ServiceStatus, AppError> {
            self.actions.lock().unwrap().push("status");
            Ok(Self::status(if self.initial_running {
                ServicePhase::Running
            } else {
                ServicePhase::Stopped
            }))
        }

        fn start(&mut self, _config_path: &std::path::Path) -> Result<ServiceStatus, AppError> {
            self.actions.lock().unwrap().push("start");
            if self.fail_start {
                Err(AppError::TunServiceUnavailable)
            } else {
                let mut status = Self::status(ServicePhase::Running);
                if self.omit_start_lease {
                    status.active_lease = None;
                }
                Ok(status)
            }
        }

        fn reload(&mut self, _config_path: &std::path::Path) -> Result<ServiceStatus, AppError> {
            self.actions.lock().unwrap().push("reload");
            if self.reload_failures > 0 {
                self.reload_failures -= 1;
                Err(AppError::TunServiceUnavailable)
            } else {
                Ok(Self::status(ServicePhase::Running))
            }
        }

        fn stop(&mut self, _reason: StopReason) -> Result<ServiceStatus, AppError> {
            self.actions.lock().unwrap().push("stop");
            let mut status = Self::status(ServicePhase::Stopped);
            if self.retain_stop_lease {
                status.active_lease = Some(Uuid::nil());
            }
            Ok(status)
        }

        fn repair_network_state(&mut self) -> Result<ServiceStatus, AppError> {
            self.actions.lock().unwrap().push("repair");
            Ok(Self::status(ServicePhase::Stopped))
        }

        fn install_routing_bundle(
            &mut self,
            _bundle: &[u8],
            _version: &str,
            _manifest_signature: &str,
            _allow_downgrade: bool,
        ) -> Result<ServiceStatus, AppError> {
            self.actions.lock().unwrap().push("install-routing");
            Ok(Self::status(ServicePhase::Stopped))
        }
    }

    fn service_manager(
        actions: Arc<Mutex<Vec<&'static str>>>,
        fail_start: bool,
        reload_failures: usize,
    ) -> CoreManager {
        service_manager_with_lease_behavior(actions, fail_start, reload_failures, false, false)
    }

    fn service_manager_with_lease_behavior(
        actions: Arc<Mutex<Vec<&'static str>>>,
        fail_start: bool,
        reload_failures: usize,
        omit_start_lease: bool,
        retain_stop_lease: bool,
    ) -> CoreManager {
        let root = std::env::temp_dir().join(format!(
            "clasht-owner-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        let active = root.join("active.yaml");
        fs::write(
            &active,
            "external-controller: 127.0.0.1:9090\nsecret: secret\n",
        )
        .unwrap();
        CoreManager::with_service(
            root.clone(),
            active,
            root.join("mihomo.log"),
            "secret".into(),
            Box::new(FakeService {
                actions,
                fail_start,
                reload_failures,
                omit_start_lease,
                retain_stop_lease,
                initial_running: false,
            }),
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

    #[test]
    fn service_owner_dispatches_start_reload_and_stop_without_a_local_process() {
        let actions = Arc::new(Mutex::new(Vec::new()));
        let mut manager = service_manager(actions.clone(), false, 0);
        assert_eq!(manager.owner(), CoreOwner::Local);
        manager.set_owner(CoreOwner::Service).unwrap();
        manager.transition(CorePhase::Starting).unwrap();
        assert_eq!(manager.start_service().unwrap().phase, CorePhase::Running);
        assert!(manager.is_running());
        manager.reload_active_config().unwrap();
        assert_eq!(manager.stop().unwrap().phase, CorePhase::Stopped);
        assert_eq!(manager.owner(), CoreOwner::Service);
        assert_eq!(
            *actions.lock().unwrap(),
            ["status", "start", "reload", "stop"]
        );
    }

    #[test]
    fn startup_adopts_an_existing_service_lease_without_starting_a_second_core() {
        let actions = Arc::new(Mutex::new(Vec::new()));
        let mut manager =
            service_manager_with_lease_behavior(actions.clone(), false, 0, false, false);
        manager.service = Box::new(FakeService {
            actions: actions.clone(),
            fail_start: false,
            reload_failures: 0,
            omit_start_lease: false,
            retain_stop_lease: false,
            initial_running: true,
        });

        assert!(manager.adopt_or_prepare_service_owner().unwrap());
        assert_eq!(manager.owner(), CoreOwner::Service);
        assert!(manager.is_running());
        assert_eq!(*actions.lock().unwrap(), ["status"]);
    }

    #[test]
    fn network_repair_is_idempotent_and_leaves_owner_release_to_the_orchestrator() {
        let actions = Arc::new(Mutex::new(Vec::new()));
        let mut manager = service_manager(actions.clone(), false, 0);
        manager.set_owner(CoreOwner::Service).unwrap();

        let status = manager.repair_tun_network_state().unwrap();
        assert_eq!(status.owner, CoreOwner::Service);
        assert_eq!(status.phase, CorePhase::Stopped);
        assert_eq!(*actions.lock().unwrap(), ["status", "repair"]);

        manager.set_owner(CoreOwner::Local).unwrap();
        manager.repair_tun_network_state().unwrap();
        assert_eq!(*actions.lock().unwrap(), ["status", "repair"]);
    }

    #[test]
    fn service_disconnect_keeps_service_ownership_and_never_falls_back_locally() {
        let actions = Arc::new(Mutex::new(Vec::new()));
        let mut manager = service_manager(actions.clone(), true, 0);
        manager.set_owner(CoreOwner::Service).unwrap();
        manager.transition(CorePhase::Starting).unwrap();

        assert!(matches!(
            manager.start_service(),
            Err(AppError::TunServiceUnavailable)
        ));
        assert_eq!(manager.status().phase, CorePhase::Error);
        assert_eq!(manager.owner(), CoreOwner::Service);
        assert!(!manager.is_running());
        assert_eq!(*actions.lock().unwrap(), ["status", "start"]);
    }

    #[test]
    fn service_start_without_a_lease_is_rejected() {
        let actions = Arc::new(Mutex::new(Vec::new()));
        let mut manager = service_manager_with_lease_behavior(actions, false, 0, true, false);
        manager.set_owner(CoreOwner::Service).unwrap();
        manager.transition(CorePhase::Starting).unwrap();

        assert!(matches!(
            manager.start_service(),
            Err(AppError::TunServiceRejected)
        ));
        assert_eq!(manager.status().phase, CorePhase::Error);
        assert!(!manager.is_running());
    }

    #[test]
    fn service_stop_with_a_retained_lease_is_rejected() {
        let actions = Arc::new(Mutex::new(Vec::new()));
        let mut manager = service_manager_with_lease_behavior(actions, false, 0, false, true);
        manager.set_owner(CoreOwner::Service).unwrap();
        manager.transition(CorePhase::Starting).unwrap();
        manager.start_service().unwrap();

        assert!(matches!(manager.stop(), Err(AppError::TunServiceRejected)));
        assert_eq!(manager.owner(), CoreOwner::Service);
        assert!(!manager.is_running());
    }

    #[test]
    fn active_core_rejects_owner_changes() {
        let mut manager = manager();
        manager.transition(CorePhase::Starting).unwrap();
        assert!(matches!(
            manager.set_owner(CoreOwner::Service),
            Err(AppError::CoreOwnerConflict)
        ));
        assert_eq!(manager.owner(), CoreOwner::Local);
    }

    #[test]
    fn service_hot_reload_failure_reloads_the_rolled_back_profile() {
        let actions = Arc::new(Mutex::new(Vec::new()));
        let mut manager = service_manager(actions.clone(), false, 1);
        manager.set_owner(CoreOwner::Service).unwrap();
        manager.transition(CorePhase::Starting).unwrap();
        manager.start_service().unwrap();
        let active = manager.active_config_path.clone();
        let previous = active.with_file_name("previous-active.yaml");
        let candidate = active.with_file_name("candidate.yaml");
        fs::write(
            &candidate,
            "external-controller: 127.0.0.1:9090\nsecret: secret\nmode: rule\n",
        )
        .unwrap();
        let transaction = ActiveConfigTransaction::begin(&active, &previous, &candidate).unwrap();

        assert!(matches!(
            manager.reload_active_config(),
            Err(AppError::TunServiceUnavailable)
        ));
        rollback_runtime(&transaction, &mut manager).unwrap();

        assert!(!fs::read_to_string(active).unwrap().contains("mode: rule"));
        assert_eq!(manager.status().phase, CorePhase::Running);
        assert_eq!(
            *actions.lock().unwrap(),
            ["status", "start", "reload", "reload"]
        );
    }
}
