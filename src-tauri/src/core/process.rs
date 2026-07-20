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
        #[cfg(target_os = "windows")]
        let process = open_process_for_exit_wait(self.pid())?;
        self.child.kill().map_err(|_| AppError::CoreStopFailed)?;
        #[cfg(target_os = "windows")]
        wait_for_process_exit(process)?;
        Ok(())
    }

    #[allow(dead_code)]
    pub fn reload_config(&self, path: &Path) -> Result<(), AppError> {
        self.adapter.reload_config(path)
    }
}

#[cfg(target_os = "windows")]
fn open_process_for_exit_wait(
    pid: u32,
) -> Result<windows_sys::Win32::Foundation::HANDLE, AppError> {
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE};

    let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
    if handle.is_null() {
        Err(AppError::CoreStopFailed)
    } else {
        Ok(handle)
    }
}

#[cfg(target_os = "windows")]
fn wait_for_process_exit(handle: windows_sys::Win32::Foundation::HANDLE) -> Result<(), AppError> {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, WAIT_OBJECT_0},
        System::Threading::WaitForSingleObject,
    };

    let result = unsafe { WaitForSingleObject(handle, 5_000) };
    unsafe { CloseHandle(handle) };
    if result == WAIT_OBJECT_0 {
        Ok(())
    } else {
        Err(AppError::CoreStopFailed)
    }
}
