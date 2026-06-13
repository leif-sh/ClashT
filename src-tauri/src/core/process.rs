use std::{
    fs,
    net::TcpListener,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

use reqwest::blocking::Client;
use tauri::AppHandle;
use tauri_plugin_shell::{
    process::{CommandChild, CommandEvent},
    ShellExt,
};

#[cfg(target_os = "windows")]
use crate::core::windows_job::ProcessJob;
use crate::error::AppError;

pub struct CoreProcess {
    child: CommandChild,
    #[cfg(target_os = "windows")]
    _job: ProcessJob,
    controller_url: String,
    secret: String,
}

impl CoreProcess {
    pub fn spawn(
        app: &AppHandle,
        runtime_dir: &Path,
        secret: &str,
    ) -> Result<(Self, tauri::async_runtime::Receiver<CommandEvent>), AppError> {
        let controller_port = available_port()?;
        let mixed_port = available_port()?;
        let config_path = write_runtime_config(runtime_dir, secret, controller_port, mixed_port)?;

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
                controller_url: format!("http://127.0.0.1:{controller_port}"),
                secret: secret.to_owned(),
            },
            receiver,
        ))
    }

    pub fn pid(&self) -> u32 {
        self.child.pid()
    }

    pub fn wait_until_healthy(&self, timeout: Duration) -> Result<(), AppError> {
        let client = Client::builder()
            .no_proxy()
            .timeout(Duration::from_millis(500))
            .build()
            .map_err(|_| AppError::CoreHealthFailed)?;
        let deadline = Instant::now() + timeout;

        while Instant::now() < deadline {
            let response = client
                .get(format!("{}/version", self.controller_url))
                .bearer_auth(&self.secret)
                .send();
            if response.is_ok_and(|response| response.status().is_success()) {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(100));
        }

        Err(AppError::CoreHealthFailed)
    }

    pub fn kill(self) -> Result<(), AppError> {
        self.child.kill().map_err(|_| AppError::CoreStopFailed)
    }
}

fn available_port() -> Result<u16, AppError> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(|_| AppError::CoreLaunchFailed)?;
    listener
        .local_addr()
        .map(|address| address.port())
        .map_err(|_| AppError::CoreLaunchFailed)
}

fn write_runtime_config(
    runtime_dir: &Path,
    secret: &str,
    controller_port: u16,
    mixed_port: u16,
) -> Result<PathBuf, AppError> {
    fs::create_dir_all(runtime_dir)?;
    let path = runtime_dir.join("mihomo-runtime.json");
    let temporary = runtime_dir.join("mihomo-runtime.json.tmp");
    let config = serde_json::json!({
        "mixed-port": mixed_port,
        "external-controller": format!("127.0.0.1:{controller_port}"),
        "secret": secret,
        "mode": "rule",
        "log-level": "info",
        "ipv6": false,
        "proxies": [],
        "proxy-groups": [],
        "rules": ["MATCH,DIRECT"]
    });
    let bytes = serde_json::to_vec_pretty(&config).map_err(|_| AppError::CoreLaunchFailed)?;
    fs::write(&temporary, bytes)?;
    if path.exists() {
        fs::remove_file(&path)?;
    }
    fs::rename(temporary, &path)?;
    Ok(path)
}
