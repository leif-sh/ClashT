use std::{
    fs,
    net::{IpAddr, SocketAddr},
    path::Path,
    sync::mpsc,
    thread,
    time::Duration,
};

use reqwest::blocking::Client;
use serde::Deserialize;
use tauri::AppHandle;
use tauri_plugin_shell::{process::CommandEvent, ShellExt};

use crate::error::AppError;

const CONTROLLER_TIMEOUT: Duration = Duration::from_secs(3);
const CONFIG_TEST_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Deserialize)]
struct RuntimeConfig {
    #[serde(rename = "external-controller")]
    external_controller: String,
    secret: String,
}

#[derive(Debug)]
pub(crate) struct MihomoAdapter {
    controller_url: String,
    secret: String,
}

impl MihomoAdapter {
    pub(crate) fn from_config(path: &Path, expected_secret: &str) -> Result<Self, AppError> {
        if !path.is_file() {
            return Err(AppError::ProfileRequired);
        }

        let bytes = fs::read(path)?;
        let config: RuntimeConfig =
            serde_yaml_ng::from_slice(&bytes).map_err(|_| AppError::InvalidRuntimeConfig)?;
        let address: SocketAddr = config
            .external_controller
            .parse()
            .map_err(|_| AppError::InvalidRuntimeConfig)?;
        if !is_loopback(address.ip()) || config.secret != expected_secret {
            return Err(AppError::InvalidRuntimeConfig);
        }

        Ok(Self {
            controller_url: format!("http://{address}"),
            secret: expected_secret.to_owned(),
        })
    }

    // 该接口会在 Profile 候选配置提交前调用；超时必须主动终止测试进程，避免阻塞应用退出。
    #[allow(dead_code)]
    pub(crate) fn test_config(
        app: &AppHandle,
        runtime_dir: &Path,
        config_path: &Path,
    ) -> Result<(), AppError> {
        if !config_path.is_file() {
            return Err(AppError::ProfileRequired);
        }

        let (mut receiver, child) = app
            .shell()
            .sidecar("mihomo")
            .map_err(|_| AppError::CoreConfigTestFailed)?
            .args([
                "-t".to_string(),
                "-d".to_string(),
                runtime_dir.display().to_string(),
                "-f".to_string(),
                config_path.display().to_string(),
            ])
            .spawn()
            .map_err(|_| AppError::CoreConfigTestFailed)?;

        let (sender, termination) = mpsc::sync_channel(1);
        thread::spawn(move || {
            while let Some(event) = receiver.blocking_recv() {
                if let CommandEvent::Terminated(payload) = event {
                    let _ = sender.send(payload.code);
                    return;
                }
            }
            let _ = sender.send(None);
        });

        match termination.recv_timeout(CONFIG_TEST_TIMEOUT) {
            Ok(Some(0)) => Ok(()),
            Ok(_) => Err(AppError::CoreConfigTestFailed),
            Err(_) => {
                let _ = child.kill();
                Err(AppError::CoreConfigTestFailed)
            }
        }
    }

    pub(crate) fn health(&self) -> Result<(), AppError> {
        let response = self
            .client()
            .map_err(|_| AppError::CoreHealthFailed)?
            .get(format!("{}/version", self.controller_url))
            .bearer_auth(&self.secret)
            .send()
            .map_err(|_| AppError::CoreHealthFailed)?;

        response
            .status()
            .is_success()
            .then_some(())
            .ok_or(AppError::CoreHealthFailed)
    }

    // 热加载路径只能由 Rust 的 Profile 切换器提供，不能接受前端传入的任意文件路径。
    #[allow(dead_code)]
    pub(crate) fn reload_config(&self, path: &Path) -> Result<(), AppError> {
        let response = self
            .client()
            .map_err(|_| AppError::CoreReloadFailed)?
            .put(format!("{}/configs?force=true", self.controller_url))
            .bearer_auth(&self.secret)
            .json(&serde_json::json!({ "path": path.display().to_string() }))
            .send()
            .map_err(|_| AppError::CoreReloadFailed)?;

        response
            .status()
            .is_success()
            .then_some(())
            .ok_or(AppError::CoreReloadFailed)
    }

    fn client(&self) -> Result<Client, reqwest::Error> {
        Client::builder()
            .no_proxy()
            .timeout(CONTROLLER_TIMEOUT)
            .build()
    }
}

fn is_loopback(address: IpAddr) -> bool {
    address.is_loopback()
}

#[cfg(test)]
mod tests {
    use super::MihomoAdapter;
    use crate::error::AppError;
    use std::{
        fs,
        path::PathBuf,
        time::{SystemTime, UNIX_EPOCH},
    };

    fn config_path() -> PathBuf {
        std::env::temp_dir()
            .join(format!(
                "clashz-runtime-config-{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ))
            .join("active.yaml")
    }

    #[test]
    fn requires_an_existing_active_profile() {
        let error = MihomoAdapter::from_config(&config_path(), "secret").unwrap_err();
        assert!(matches!(error, AppError::ProfileRequired));
    }

    #[test]
    fn accepts_a_loopback_controller_with_the_expected_secret() {
        let path = config_path();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            &path,
            "external-controller: 127.0.0.1:9090\nsecret: expected\n",
        )
        .unwrap();

        assert!(MihomoAdapter::from_config(&path, "expected").is_ok());
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn rejects_remote_controllers_and_unmanaged_secrets() {
        let path = config_path();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            &path,
            "external-controller: 0.0.0.0:9090\nsecret: unexpected\n",
        )
        .unwrap();

        let error = MihomoAdapter::from_config(&path, "expected").unwrap_err();
        assert!(matches!(error, AppError::InvalidRuntimeConfig));
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}
