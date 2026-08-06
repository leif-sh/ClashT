#[cfg(windows)]
mod windows_runtime {
    use std::{
        collections::BTreeSet,
        fs::OpenOptions,
        io::{Read, Write},
        net::{SocketAddr, TcpStream},
        os::windows::process::CommandExt,
        path::{Path, PathBuf},
        process::{Child, Command, Stdio},
        sync::{
            atomic::{AtomicBool, Ordering},
            Arc,
        },
        thread,
        time::{Duration, Instant},
    };

    use thiserror::Error;
    use uuid::Uuid;

    use crate::{
        core::ValidatedConfig,
        ledger::{LeaseLedger, LeasePhase, NetworkLease},
        network::{
            cleanup_windows_managed_objects, created_objects, snapshot_windows_network_objects,
            tun_network_ready, NetworkRecoveryBackend, NetworkRecoveryError,
        },
        provision::ServiceDataPaths,
    };

    const HEALTH_TIMEOUT: Duration = Duration::from_secs(10);
    const TUN_READY_TIMEOUT: Duration = Duration::from_secs(5);
    const STOP_TIMEOUT: Duration = Duration::from_secs(1);
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    #[derive(Debug, Error)]
    pub enum PrivilegedCoreError {
        #[error("the fixed privileged core asset is unavailable")]
        Asset,
        #[error("the privileged core configuration could not be committed")]
        Config,
        #[error("the privileged core process could not be started")]
        Start,
        #[error("the privileged core process could not be stopped")]
        Stop,
        #[error("the privileged core did not become healthy")]
        Health,
        #[error("the managed network state could not be recovered")]
        Network,
        #[error("a privileged core is already active")]
        AlreadyRunning,
    }

    pub struct PrivilegedCore {
        mihomo: PathBuf,
        runtime_dir: PathBuf,
        config_path: PathBuf,
        log_path: PathBuf,
        ledger: LeaseLedger,
        active: Option<ActiveCore>,
        recovery_lease: Option<NetworkLease>,
        last_config: Option<ValidatedConfig>,
        recovery_attempts: u8,
        stop_requested: Arc<AtomicBool>,
    }

    struct ActiveCore {
        child: Child,
        job: ProcessJob,
        lease: NetworkLease,
        config: ValidatedConfig,
    }

    impl PrivilegedCore {
        pub fn new(
            paths: &ServiceDataPaths,
            stop_requested: Arc<AtomicBool>,
        ) -> Result<Self, PrivilegedCoreError> {
            let mihomo = crate::installer::verified_mihomo_current()
                .map_err(|_| PrivilegedCoreError::Asset)?;
            crate::installer::provision_routing_assets_current(&paths.runtime)
                .map_err(|_| PrivilegedCoreError::Asset)?;
            let ledger = LeaseLedger::new(paths.state.join("network-lease.json"));
            if let Some(stale) = ledger.load().map_err(|_| PrivilegedCoreError::Network)? {
                cleanup_windows_managed_objects(&stale.managed_objects)
                    .map_err(|_| PrivilegedCoreError::Network)?;
                ledger
                    .clear(stale.lease_id)
                    .map_err(|_| PrivilegedCoreError::Network)?;
            }
            Ok(Self {
                mihomo,
                runtime_dir: paths.runtime.clone(),
                config_path: paths.runtime.join("tun-active.yaml"),
                log_path: paths.logs.join("mihomo-tun.log"),
                ledger,
                active: None,
                recovery_lease: None,
                last_config: None,
                recovery_attempts: 0,
                stop_requested,
            })
        }

        pub fn active_lease(&self) -> Option<Uuid> {
            self.active
                .as_ref()
                .map(|active| active.lease.lease_id)
                .or_else(|| self.recovery_lease.as_ref().map(|lease| lease.lease_id))
        }

        pub fn start(&mut self, config: &ValidatedConfig) -> Result<Uuid, PrivilegedCoreError> {
            if self.active.is_some() || self.recovery_lease.is_some() {
                return Err(PrivilegedCoreError::AlreadyRunning);
            }
            self.recovery_attempts = 0;
            self.start_with_lease(config, Uuid::new_v4())
        }

        fn start_with_lease(
            &mut self,
            config: &ValidatedConfig,
            lease_id: Uuid,
        ) -> Result<Uuid, PrivilegedCoreError> {
            if self.active.is_some() {
                return Err(PrivilegedCoreError::AlreadyRunning);
            }
            let controller_secret = controller_secret(config)?;
            commit_config(&self.config_path, &config.bytes)?;
            let objects_before =
                snapshot_windows_network_objects().map_err(|_| PrivilegedCoreError::Network)?;
            let log = OpenOptions::new()
                .create(true)
                .append(true)
                .open(&self.log_path)
                .map_err(|_| PrivilegedCoreError::Start)?;
            let error_log = log.try_clone().map_err(|_| PrivilegedCoreError::Start)?;
            let mut child = Command::new(&self.mihomo)
                .creation_flags(CREATE_NO_WINDOW)
                .args(["-d"])
                .arg(&self.runtime_dir)
                .args(["-f"])
                .arg(&self.config_path)
                .stdin(Stdio::null())
                .stdout(Stdio::from(log))
                .stderr(Stdio::from(error_log))
                .spawn()
                .map_err(|_| PrivilegedCoreError::Start)?;
            let job = match ProcessJob::attach(child.id()) {
                Ok(job) => job,
                Err(error) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(error);
                }
            };
            let mut lease = NetworkLease {
                lease_id,
                core_pid: child.id(),
                phase: LeasePhase::Preparing,
                recovery_attempts: self.recovery_attempts,
                managed_objects: BTreeSet::new(),
            };
            if self.ledger.store(&lease).is_err() {
                let _ = self.rollback_start(&mut child, job, lease_id, &objects_before);
                return Err(PrivilegedCoreError::Network);
            }
            if wait_until_healthy(&mut child, &controller_secret, &self.stop_requested).is_err() {
                return match self.rollback_start(&mut child, job, lease_id, &objects_before) {
                    Ok(()) => Err(PrivilegedCoreError::Health),
                    Err(error) => Err(error),
                };
            }
            lease.managed_objects =
                match wait_until_tun_ready(&mut child, &objects_before, &self.stop_requested) {
                    Ok(objects) => objects,
                    Err(error) => {
                        let _ = self.rollback_start(&mut child, job, lease_id, &objects_before);
                        return Err(error);
                    }
                };
            if !tun_network_ready(&lease.managed_objects) {
                let _ = self.rollback_start(&mut child, job, lease_id, &objects_before);
                return Err(PrivilegedCoreError::Health);
            }
            if self.ledger.store(&lease).is_err() {
                let _ = self.rollback_start(&mut child, job, lease_id, &objects_before);
                return Err(PrivilegedCoreError::Network);
            }
            lease.phase = LeasePhase::Active;
            if self.ledger.store(&lease).is_err() {
                let _ = self.rollback_start(&mut child, job, lease_id, &objects_before);
                return Err(PrivilegedCoreError::Network);
            }
            self.active = Some(ActiveCore {
                child,
                job,
                lease,
                config: config.clone(),
            });
            self.recovery_lease = None;
            self.last_config = Some(config.clone());
            Ok(lease_id)
        }

        pub fn stop(&mut self) -> Result<(), PrivilegedCoreError> {
            self.stop_active()?;
            if let Some(lease) = self.recovery_lease.take() {
                cleanup_windows_managed_objects(&lease.managed_objects)
                    .map_err(|_| PrivilegedCoreError::Network)?;
                self.ledger
                    .clear(lease.lease_id)
                    .map_err(|_| PrivilegedCoreError::Network)?;
            }
            self.last_config = None;
            self.recovery_attempts = 0;
            Ok(())
        }

        fn stop_active(&mut self) -> Result<(), PrivilegedCoreError> {
            let Some(mut active) = self.active.take() else {
                return Ok(());
            };
            active.lease.phase = LeasePhase::Cleaning;
            if self.ledger.store(&active.lease).is_err() {
                self.active = Some(active);
                return Err(PrivilegedCoreError::Network);
            }
            let recovery_lease = active.lease.clone();
            drop(active.job);
            if wait_for_exit(&mut active.child).is_err()
                || cleanup_windows_managed_objects(&active.lease.managed_objects).is_err()
                || self.ledger.clear(active.lease.lease_id).is_err()
            {
                self.retain_failed_recovery(recovery_lease, false)?;
                return Err(PrivilegedCoreError::Network);
            }
            Ok(())
        }

        pub fn reload(&mut self, config: &ValidatedConfig) -> Result<Uuid, PrivilegedCoreError> {
            let lease = self
                .active
                .as_ref()
                .map(|active| active.lease.clone())
                .ok_or(PrivilegedCoreError::Network)?;
            self.stop_active()?;
            self.recovery_attempts = 0;
            self.last_config = Some(config.clone());
            match self.start_with_lease(config, lease.lease_id) {
                Ok(lease_id) => Ok(lease_id),
                Err(error) => {
                    self.retain_failed_recovery(lease, true)?;
                    Err(error)
                }
            }
        }

        fn retain_failed_recovery(
            &mut self,
            mut lease: NetworkLease,
            clear_managed_objects: bool,
        ) -> Result<(), PrivilegedCoreError> {
            lease.phase = LeasePhase::RecoveryRequired;
            lease.recovery_attempts = self.recovery_attempts;
            if clear_managed_objects {
                lease.managed_objects.clear();
            }
            self.ledger
                .store(&lease)
                .map_err(|_| PrivilegedCoreError::Network)?;
            self.recovery_lease = Some(lease);
            Ok(())
        }

        fn rollback_start(
            &self,
            child: &mut Child,
            job: ProcessJob,
            lease_id: Uuid,
            objects_before: &BTreeSet<crate::network::NetworkObjectId>,
        ) -> Result<(), PrivilegedCoreError> {
            drop(job);
            wait_for_exit(child)?;
            let objects_after =
                snapshot_windows_network_objects().map_err(|_| PrivilegedCoreError::Network)?;
            let managed = created_objects(objects_before, &objects_after)
                .map_err(|_| PrivilegedCoreError::Network)?;
            cleanup_windows_managed_objects(&managed).map_err(|_| PrivilegedCoreError::Network)?;
            self.ledger
                .clear(lease_id)
                .map_err(|_| PrivilegedCoreError::Network)
        }
    }

    impl NetworkRecoveryBackend for PrivilegedCore {
        fn health_check(&mut self) -> Result<bool, NetworkRecoveryError> {
            let Some(active) = self.active.as_mut() else {
                return Ok(false);
            };
            if active
                .child
                .try_wait()
                .map_err(|_| NetworkRecoveryError::Backend)?
                .is_some()
            {
                return Ok(false);
            }
            let secret =
                controller_secret(&active.config).map_err(|_| NetworkRecoveryError::Backend)?;
            Ok(controller_health(&secret).is_ok())
        }

        fn record_recovery_attempt(&mut self, attempts: u8) -> Result<(), NetworkRecoveryError> {
            self.recovery_attempts = attempts;
            if let Some(active) = self.active.as_mut() {
                active.lease.recovery_attempts = attempts;
                self.ledger
                    .store(&active.lease)
                    .map_err(|_| NetworkRecoveryError::Backend)?;
            } else if let Some(lease) = self.recovery_lease.as_mut() {
                lease.recovery_attempts = attempts;
                self.ledger
                    .store(lease)
                    .map_err(|_| NetworkRecoveryError::Backend)?;
            }
            Ok(())
        }

        fn restart_and_check(&mut self) -> Result<bool, NetworkRecoveryError> {
            let config = self
                .last_config
                .clone()
                .ok_or(NetworkRecoveryError::Backend)?;
            let lease = self
                .active
                .as_ref()
                .map(|active| active.lease.clone())
                .or_else(|| self.recovery_lease.clone())
                .ok_or(NetworkRecoveryError::Backend)?;
            if self.active.is_some() {
                self.stop_active()
                    .map_err(|_| NetworkRecoveryError::Backend)?;
            }
            self.recovery_lease = None;
            if self.start_with_lease(&config, lease.lease_id).is_err() {
                self.retain_failed_recovery(lease, true)
                    .map_err(|_| NetworkRecoveryError::Backend)?;
                return Ok(false);
            }
            Ok(true)
        }

        fn stop_core(&mut self) -> Result<(), NetworkRecoveryError> {
            self.stop_active()
                .map_err(|_| NetworkRecoveryError::Backend)
        }

        fn cleanup_managed_objects(&mut self) -> Result<(), NetworkRecoveryError> {
            if self.active.is_some() {
                self.stop_active()
                    .map_err(|_| NetworkRecoveryError::Backend)
            } else if let Some(lease) = self.recovery_lease.take() {
                cleanup_windows_managed_objects(&lease.managed_objects)
                    .map_err(|_| NetworkRecoveryError::Backend)?;
                self.ledger
                    .clear(lease.lease_id)
                    .map_err(|_| NetworkRecoveryError::Backend)
            } else {
                Ok(())
            }
        }
    }

    fn controller_secret(config: &ValidatedConfig) -> Result<String, PrivilegedCoreError> {
        let value: serde_yaml_ng::Value =
            serde_yaml_ng::from_slice(&config.bytes).map_err(|_| PrivilegedCoreError::Config)?;
        value["secret"]
            .as_str()
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
            .ok_or(PrivilegedCoreError::Config)
    }

    fn wait_until_tun_ready(
        child: &mut Child,
        objects_before: &BTreeSet<crate::network::NetworkObjectId>,
        stop_requested: &AtomicBool,
    ) -> Result<BTreeSet<crate::network::NetworkObjectId>, PrivilegedCoreError> {
        let deadline = Instant::now() + TUN_READY_TIMEOUT;
        loop {
            if stop_requested.load(Ordering::Acquire)
                || child
                    .try_wait()
                    .map_err(|_| PrivilegedCoreError::Health)?
                    .is_some()
            {
                return Err(PrivilegedCoreError::Health);
            }
            let objects_after =
                snapshot_windows_network_objects().map_err(|_| PrivilegedCoreError::Network)?;
            let managed = created_objects(objects_before, &objects_after)
                .map_err(|_| PrivilegedCoreError::Network)?;
            if tun_network_ready(&managed) {
                return Ok(managed);
            }
            if Instant::now() >= deadline {
                return Err(PrivilegedCoreError::Health);
            }
            thread::sleep(Duration::from_millis(50));
        }
    }

    fn commit_config(path: &Path, bytes: &[u8]) -> Result<(), PrivilegedCoreError> {
        let temp = path.with_extension(format!("{}.tmp", Uuid::new_v4()));
        let result = (|| {
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temp)
                .map_err(|_| PrivilegedCoreError::Config)?;
            file.write_all(bytes)
                .map_err(|_| PrivilegedCoreError::Config)?;
            file.sync_all().map_err(|_| PrivilegedCoreError::Config)?;
            drop(file);
            atomic_replace(&temp, path)
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(temp);
        }
        result
    }

    fn atomic_replace(source: &Path, destination: &Path) -> Result<(), PrivilegedCoreError> {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::{
            MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
        };

        let source: Vec<u16> = source.as_os_str().encode_wide().chain(Some(0)).collect();
        let destination: Vec<u16> = destination
            .as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect();
        if unsafe {
            MoveFileExW(
                source.as_ptr(),
                destination.as_ptr(),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        } == 0
        {
            Err(PrivilegedCoreError::Config)
        } else {
            Ok(())
        }
    }

    fn wait_until_healthy(
        child: &mut Child,
        secret: &str,
        stop_requested: &AtomicBool,
    ) -> Result<(), PrivilegedCoreError> {
        let deadline = Instant::now() + HEALTH_TIMEOUT;
        while Instant::now() < deadline {
            if stop_requested.load(Ordering::Acquire) {
                return Err(PrivilegedCoreError::Stop);
            }
            if child
                .try_wait()
                .map_err(|_| PrivilegedCoreError::Start)?
                .is_some()
            {
                return Err(PrivilegedCoreError::Health);
            }
            if controller_health(secret).is_ok() {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(100));
        }
        Err(PrivilegedCoreError::Health)
    }

    fn controller_health(secret: &str) -> Result<(), PrivilegedCoreError> {
        let address: SocketAddr = "127.0.0.1:9090".parse().expect("fixed controller address");
        let mut stream = TcpStream::connect_timeout(&address, Duration::from_millis(250))
            .map_err(|_| PrivilegedCoreError::Health)?;
        stream
            .set_read_timeout(Some(Duration::from_millis(250)))
            .map_err(|_| PrivilegedCoreError::Health)?;
        let request = format!(
            "GET /version HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {secret}\r\nConnection: close\r\n\r\n"
        );
        stream
            .write_all(request.as_bytes())
            .map_err(|_| PrivilegedCoreError::Health)?;
        let mut response = [0_u8; 128];
        let read = stream
            .read(&mut response)
            .map_err(|_| PrivilegedCoreError::Health)?;
        if response[..read].starts_with(b"HTTP/1.1 200") {
            Ok(())
        } else {
            Err(PrivilegedCoreError::Health)
        }
    }

    fn wait_for_exit(child: &mut Child) -> Result<(), PrivilegedCoreError> {
        let deadline = Instant::now() + STOP_TIMEOUT;
        while Instant::now() < deadline {
            if child
                .try_wait()
                .map_err(|_| PrivilegedCoreError::Stop)?
                .is_some()
            {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(50));
        }
        let _ = child.kill();
        child.wait().map_err(|_| PrivilegedCoreError::Stop)?;
        Ok(())
    }

    struct ProcessJob {
        handle: windows_sys::Win32::Foundation::HANDLE,
    }

    // SAFETY: a Windows kernel handle is valid process-wide. ProcessJob has unique ownership and
    // closes the handle only from Drop, so moving it to the serialized service worker is safe.
    unsafe impl Send for ProcessJob {}

    impl ProcessJob {
        fn attach(pid: u32) -> Result<Self, PrivilegedCoreError> {
            use std::{ffi::c_void, mem::size_of};
            use windows_sys::Win32::{
                Foundation::CloseHandle,
                System::{
                    JobObjects::{
                        AssignProcessToJobObject, CreateJobObjectW,
                        JobObjectExtendedLimitInformation, SetInformationJobObject,
                        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
                    },
                    Threading::{OpenProcess, PROCESS_SET_QUOTA, PROCESS_TERMINATE},
                },
            };

            let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
            if handle.is_null() {
                return Err(PrivilegedCoreError::Start);
            }
            let job = Self { handle };
            let mut information: JOBOBJECT_EXTENDED_LIMIT_INFORMATION =
                unsafe { std::mem::zeroed() };
            information.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if unsafe {
                SetInformationJobObject(
                    handle,
                    JobObjectExtendedLimitInformation,
                    (&information as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast::<c_void>(),
                    size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                )
            } == 0
            {
                return Err(PrivilegedCoreError::Start);
            }
            let process = unsafe { OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, 0, pid) };
            if process.is_null() {
                return Err(PrivilegedCoreError::Start);
            }
            let assigned = unsafe { AssignProcessToJobObject(handle, process) };
            unsafe { CloseHandle(process) };
            if assigned == 0 {
                return Err(PrivilegedCoreError::Start);
            }
            Ok(job)
        }
    }

    impl Drop for ProcessJob {
        fn drop(&mut self) {
            unsafe { windows_sys::Win32::Foundation::CloseHandle(self.handle) };
        }
    }

    impl Drop for PrivilegedCore {
        fn drop(&mut self) {
            let _ = self.stop();
        }
    }

    #[cfg(test)]
    mod tests {
        use std::{
            process::{Command, Stdio},
            sync::atomic::AtomicBool,
            time::{Duration, Instant},
        };

        use sha2::{Digest, Sha256};

        use super::{commit_config, controller_secret, wait_until_healthy, PrivilegedCoreError};

        #[test]
        fn controller_secret_is_read_only_from_the_hardened_config() {
            let source = b"secret: fixed-controller\nrules: [MATCH,DIRECT]\n";
            let config =
                crate::core::harden_tun_config(source, Sha256::digest(source).into()).unwrap();
            assert_eq!(controller_secret(&config).unwrap(), "fixed-controller");
        }

        #[test]
        fn config_commit_atomically_replaces_the_previous_candidate() {
            let root = tempfile::tempdir().unwrap();
            let path = root.path().join("tun-active.yaml");
            commit_config(&path, b"first").unwrap();
            commit_config(&path, b"second").unwrap();
            assert_eq!(std::fs::read(&path).unwrap(), b"second");
            assert_eq!(
                std::fs::read_dir(root.path())
                    .unwrap()
                    .filter_map(Result::ok)
                    .count(),
                1
            );
        }

        #[test]
        fn health_wait_is_cancelled_immediately_during_service_shutdown() {
            let mut child = Command::new("cmd.exe")
                .args(["/C", "ping 127.0.0.1 -n 30 > NUL"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            let stop_requested = AtomicBool::new(true);
            let started = Instant::now();

            let result = wait_until_healthy(&mut child, "unused", &stop_requested);

            let _ = child.kill();
            let _ = child.wait();
            assert!(matches!(result, Err(PrivilegedCoreError::Stop)));
            assert!(started.elapsed() < Duration::from_millis(500));
        }
    }
}

#[cfg(windows)]
pub use windows_runtime::{PrivilegedCore, PrivilegedCoreError};
