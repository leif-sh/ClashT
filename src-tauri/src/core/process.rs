use std::{
    path::Path,
    thread,
    time::{Duration, Instant},
};

use tauri::AppHandle;
use tauri_plugin_shell::{
    process::{CommandChild, CommandEvent},
    ShellExt,
};

#[cfg(target_os = "windows")]
use crate::core::windows_job::ProcessJob;
use crate::{core::MihomoAdapter, error::AppError};

pub struct CoreProcess {
    child: CommandChild,
    #[cfg(target_os = "windows")]
    _job: ProcessJob,
    adapter: MihomoAdapter,
}

impl CoreProcess {
    pub fn spawn(
        app: &AppHandle,
        runtime_dir: &Path,
        config_path: &Path,
        secret: &str,
    ) -> Result<(Self, tauri::async_runtime::Receiver<CommandEvent>), AppError> {
        let adapter = MihomoAdapter::from_config(config_path, secret)?;

        let (receiver, child) = app
            .shell()
            .sidecar("mihomo")
            .map_err(|_| AppError::CoreLaunchFailed)?
            .args([
                "-d".to_string(),
                runtime_dir.display().to_string(),
                "-f".to_string(),
                config_path.display().to_string(),
            ])
            .spawn()
            .map_err(|_| AppError::CoreLaunchFailed)?;

        #[cfg(target_os = "windows")]
        let job = match ProcessJob::attach(child.pid()) {
            Ok(job) => job,
            Err(error) => {
                let _ = child.kill();
                return Err(error);
            }
        };

        Ok((
            Self {
                child,
                #[cfg(target_os = "windows")]
                _job: job,
                adapter,
            },
            receiver,
        ))
    }

    pub fn pid(&self) -> u32 {
        self.child.pid()
    }

    pub fn wait_until_healthy(&self, timeout: Duration) -> Result<(), AppError> {
        let deadline = Instant::now() + timeout;

        while Instant::now() < deadline {
            if self.adapter.health().is_ok() {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(100));
        }

        Err(AppError::CoreHealthFailed)
    }

    pub fn kill(self) -> Result<(), AppError> {
        self.child.kill().map_err(|_| AppError::CoreStopFailed)
    }

    #[allow(dead_code)]
    pub fn reload_config(&self, path: &Path) -> Result<(), AppError> {
        self.adapter.reload_config(path)
    }
}
