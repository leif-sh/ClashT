use std::{
    fmt::Write as _,
    fs,
    net::{IpAddr, SocketAddr},
    path::Path,
    sync::mpsc::{self, RecvTimeoutError},
    thread,
    time::Duration,
};

use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use tauri::AppHandle;
use tauri_plugin_shell::{process::CommandEvent, ShellExt};
use url::Url;

use crate::{
    error::AppError,
    profile::sanitize_mihomo_error,
    proxy::{DelayResult, ProxyAvailability, ProxyGroup, ProxyGroupKind, ProxyNode, RuntimeMode},
};

const CONTROLLER_TIMEOUT: Duration = Duration::from_secs(3);
const INITIAL_CONFIG_TEST_TIMEOUT: Duration = Duration::from_secs(20);
const RETRY_CONFIG_TEST_TIMEOUT: Duration = Duration::from_secs(10);
const CONFIG_TEST_RETRY_DELAY: Duration = Duration::from_millis(500);
const MAX_CONFIG_TEST_OUTPUT_BYTES: usize = 8 * 1024;
#[allow(dead_code)]
const DELAY_TEST_URL: &str = "https://www.gstatic.com/generate_204";
#[allow(dead_code)]
const MAX_DELAY_TEST_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Deserialize)]
struct RuntimeConfig {
    #[serde(rename = "external-controller")]
    external_controller: String,
    secret: String,
}

#[allow(dead_code)]
#[derive(Debug, Deserialize)]
struct ProxiesResponse {
    proxies: serde_json::Map<String, serde_json::Value>,
}

#[allow(dead_code)]
#[derive(Debug, Deserialize)]
struct ControllerProxy {
    #[serde(rename = "type")]
    proxy_type: String,
    #[serde(default)]
    all: Vec<String>,
    now: Option<String>,
    alive: Option<bool>,
    #[serde(default)]
    history: Vec<DelayHistory>,
}

#[allow(dead_code)]
#[derive(Debug, Deserialize)]
struct DelayHistory {
    delay: u32,
}

#[allow(dead_code)]
#[derive(Debug, Deserialize)]
struct RuntimeConfigResponse {
    mode: RuntimeMode,
}

#[allow(dead_code)]
#[derive(Debug, Deserialize)]
struct DelayResponse {
    delay: u32,
}

#[allow(dead_code)]
#[derive(Debug, Serialize)]
struct SelectionRequest<'a> {
    name: &'a str,
}

#[allow(dead_code)]
pub(crate) trait RuntimeCoreAdapter {
    fn proxy_groups(&self) -> Result<Vec<ProxyGroup>, AppError>;
    fn select_proxy(&self, group: &str, proxy: &str) -> Result<(), AppError>;
    fn delay_test(&self, proxy: &str, timeout: Duration) -> Result<DelayResult, AppError>;
    fn runtime_mode(&self) -> Result<RuntimeMode, AppError>;
}

#[derive(Clone, Debug)]
pub(crate) struct MihomoAdapter {
    controller_url: String,
    secret: String,
}

impl MihomoAdapter {
    pub(crate) fn websocket_request(&self, endpoint: &str) -> Result<String, AppError> {
        if !matches!(endpoint, "traffic" | "connections") && !endpoint.starts_with("logs?level=") {
            return Err(AppError::MonitoringProtocolInvalid);
        }
        Ok(format!(
            "{}/{}",
            self.controller_url.replacen("http://", "ws://", 1),
            endpoint
        ))
    }

    pub(crate) fn secret(&self) -> &str {
        &self.secret
    }

    pub(crate) fn close_connection(&self, id: Option<&str>) -> Result<(), AppError> {
        let url = match id {
            Some(id) => self.endpoint(&["connections", id])?,
            None => self.endpoint(&["connections"])?,
        };
        let response = self
            .client()
            .map_err(|_| AppError::ControllerUnavailable)?
            .delete(url)
            .bearer_auth(&self.secret)
            .send()
            .map_err(|_| AppError::ControllerUnavailable)?;
        response
            .status()
            .is_success()
            .then_some(())
            .ok_or(AppError::ConnectionCloseUnconfirmed)
    }

    pub(crate) fn flush_dns_cache(&self) -> Result<(), AppError> {
        let response = self
            .client()
            .map_err(|_| AppError::ControllerUnavailable)?
            .post(format!("{}/cache/dns/flush", self.controller_url))
            .bearer_auth(&self.secret)
            .send()
            .map_err(|_| AppError::ControllerUnavailable)?;
        response
            .status()
            .is_success()
            .then_some(())
            .ok_or(AppError::ControllerUnavailable)
    }

    pub(crate) fn connection_ids(&self) -> Result<Vec<String>, AppError> {
        let response = self
            .client()
            .map_err(|_| AppError::ControllerUnavailable)?
            .get(self.endpoint(&["connections"])?)
            .bearer_auth(&self.secret)
            .send()
            .map_err(|_| AppError::ControllerUnavailable)?;
        if !response.status().is_success() {
            return Err(AppError::ControllerUnavailable);
        }
        let value: serde_json::Value = response
            .json()
            .map_err(|_| AppError::MonitoringProtocolInvalid)?;
        let empty = Vec::new();
        let connections = match value.get("connections") {
            Some(serde_json::Value::Array(connections)) => connections,
            Some(serde_json::Value::Null) => &empty,
            _ => return Err(AppError::MonitoringProtocolInvalid),
        };
        Ok(connections
            .iter()
            .filter_map(|item| item.get("id").and_then(serde_json::Value::as_str))
            .map(str::to_owned)
            .collect())
    }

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
        Self::test_config_with_retry(app, runtime_dir, config_path, || {})
    }

    pub(crate) fn test_config_with_retry<F>(
        app: &AppHandle,
        runtime_dir: &Path,
        config_path: &Path,
        on_retry: F,
    ) -> Result<(), AppError>
    where
        F: FnOnce(),
    {
        match Self::test_config_once(app, runtime_dir, config_path, INITIAL_CONFIG_TEST_TIMEOUT) {
            Err(error) if is_transient_config_test_error(&error) => {
                on_retry();
                thread::sleep(CONFIG_TEST_RETRY_DELAY);
                Self::test_config_once(app, runtime_dir, config_path, RETRY_CONFIG_TEST_TIMEOUT)
            }
            result => result,
        }
    }

    fn test_config_once(
        app: &AppHandle,
        runtime_dir: &Path,
        config_path: &Path,
        timeout: Duration,
    ) -> Result<(), AppError> {
        if !config_path.is_file() {
            return Err(AppError::ProfileRequired);
        }

        let (mut receiver, child) = app
            .shell()
            .sidecar("mihomo")
            .map_err(|_| AppError::CoreConfigTestLaunchFailed)?
            .args([
                "-t".to_string(),
                "-d".to_string(),
                runtime_dir.display().to_string(),
                "-f".to_string(),
                config_path.display().to_string(),
            ])
            .spawn()
            .map_err(|_| AppError::CoreConfigTestLaunchFailed)?;

        let (sender, termination) = mpsc::sync_channel(1);
        thread::spawn(move || {
            let mut output = Vec::new();
            while let Some(event) = receiver.blocking_recv() {
                match event {
                    CommandEvent::Stdout(bytes) | CommandEvent::Stderr(bytes) => {
                        append_bounded_output(&mut output, &bytes);
                    }
                    CommandEvent::Terminated(payload) => {
                        let _ = sender.send((payload.code, output));
                        return;
                    }
                    _ => {}
                }
            }
            let _ = sender.send((None, output));
        });

        match termination.recv_timeout(timeout) {
            Ok((code, output)) => {
                let result = classify_config_test_exit(code, &output);
                if matches!(result, Err(AppError::CoreConfigTestProcessFailed)) {
                    let _ = child.kill();
                }
                result
            }
            Err(RecvTimeoutError::Disconnected) => {
                let _ = child.kill();
                Err(AppError::CoreConfigTestProcessFailed)
            }
            Err(RecvTimeoutError::Timeout) => {
                let _ = child.kill();
                Err(AppError::CoreConfigTestTimeout)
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

    #[allow(dead_code)]
    fn endpoint(&self, segments: &[&str]) -> Result<Url, AppError> {
        let encoded_path = segments
            .iter()
            .map(|segment| encode_path_segment(segment))
            .collect::<Vec<_>>()
            .join("/");
        Url::parse(&format!("{}/{encoded_path}", self.controller_url))
            .map_err(|_| AppError::InvalidRuntimeConfig)
    }

    #[allow(dead_code)]
    fn group(&self, name: &str) -> Result<ProxyGroup, AppError> {
        self.proxy_groups()?
            .into_iter()
            .find(|group| group.name == name)
            .ok_or(AppError::ProxyGroupNotFound)
    }
}

fn append_bounded_output(output: &mut Vec<u8>, bytes: &[u8]) {
    if bytes.len() >= MAX_CONFIG_TEST_OUTPUT_BYTES {
        output.clear();
        output.extend_from_slice(&bytes[bytes.len() - MAX_CONFIG_TEST_OUTPUT_BYTES..]);
        return;
    }
    let overflow = output
        .len()
        .saturating_add(bytes.len())
        .saturating_sub(MAX_CONFIG_TEST_OUTPUT_BYTES);
    if overflow > 0 {
        output.drain(..overflow);
    }
    output.extend_from_slice(bytes);
}

fn classify_config_test_exit(code: Option<i32>, output: &[u8]) -> Result<(), AppError> {
    match code {
        Some(0) => Ok(()),
        Some(_) => Err(AppError::CoreConfigTestFailed(sanitize_mihomo_error(
            &String::from_utf8_lossy(output),
        ))),
        None => Err(AppError::CoreConfigTestProcessFailed),
    }
}

fn is_transient_config_test_error(error: &AppError) -> bool {
    matches!(
        error,
        AppError::CoreConfigTestLaunchFailed
            | AppError::CoreConfigTestTimeout
            | AppError::CoreConfigTestProcessFailed
    )
}

impl RuntimeCoreAdapter for MihomoAdapter {
    fn proxy_groups(&self) -> Result<Vec<ProxyGroup>, AppError> {
        let response = self
            .client()
            .map_err(|_| AppError::ControllerUnavailable)?
            .get(self.endpoint(&["proxies"])?)
            .bearer_auth(&self.secret)
            .send()
            .map_err(|_| AppError::ControllerUnavailable)?;

        if !response.status().is_success() {
            return Err(AppError::ControllerUnavailable);
        }

        let response = response
            .json::<ProxiesResponse>()
            .map_err(|_| AppError::ControllerUnavailable)?;
        let decoded = response
            .proxies
            .iter()
            .filter_map(|(name, value)| {
                serde_json::from_value::<ControllerProxy>(value.clone())
                    .ok()
                    .map(|proxy| (name, proxy))
            })
            .collect::<std::collections::HashMap<_, _>>();

        let mut groups = decoded
            .iter()
            .filter(|(_, proxy)| !proxy.all.is_empty())
            .map(|(name, group)| {
                let kind = group_kind(name, &group.proxy_type);
                let nodes = group
                    .all
                    .iter()
                    .map(|node_name| {
                        let node = decoded.get(node_name);
                        let delay_ms = node.and_then(|node| {
                            node.history
                                .iter()
                                .rev()
                                .find_map(|entry| (entry.delay > 0).then_some(entry.delay))
                        });
                        let availability = match (node.and_then(|node| node.alive), delay_ms) {
                            (_, Some(_)) => ProxyAvailability::Available,
                            (Some(false), None) => ProxyAvailability::Failed,
                            _ => ProxyAvailability::Unknown,
                        };

                        ProxyNode {
                            name: node_name.clone(),
                            proxy_type: node
                                .map(|node| node.proxy_type.clone())
                                .unwrap_or_else(|| "Unknown".to_string()),
                            delay_ms,
                            availability,
                        }
                    })
                    .collect();

                ProxyGroup {
                    name: name.to_string(),
                    selectable: matches!(kind, ProxyGroupKind::Select | ProxyGroupKind::Global),
                    kind,
                    current: group.now.clone(),
                    nodes,
                }
            })
            .collect::<Vec<_>>();
        groups.sort_by(|left, right| left.name.cmp(&right.name));
        Ok(groups)
    }

    fn select_proxy(&self, group: &str, proxy: &str) -> Result<(), AppError> {
        let current = self.group(group)?;
        if !current.selectable {
            return Err(AppError::ProxyGroupNotSelectable);
        }
        if !current.nodes.iter().any(|node| node.name == proxy) {
            return Err(AppError::ProxyNodeNotFound);
        }

        let response = self
            .client()
            .map_err(|_| AppError::ControllerUnavailable)?
            .put(self.endpoint(&["proxies", group])?)
            .bearer_auth(&self.secret)
            .json(&SelectionRequest { name: proxy })
            .send()
            .map_err(|_| AppError::ControllerUnavailable)?;
        if response.status().as_u16() == 404 {
            return Err(AppError::ProxyGroupNotFound);
        }
        if !response.status().is_success() {
            return Err(AppError::ProxyNodeNotFound);
        }

        (self.group(group)?.current.as_deref() == Some(proxy))
            .then_some(())
            .ok_or(AppError::ProxySelectionUnconfirmed)
    }

    fn delay_test(&self, proxy: &str, timeout: Duration) -> Result<DelayResult, AppError> {
        let timeout = timeout.min(MAX_DELAY_TEST_TIMEOUT);
        let mut endpoint = self.endpoint(&["proxies", proxy, "delay"])?;
        let timeout_ms = timeout.as_millis().to_string();
        endpoint
            .query_pairs_mut()
            .append_pair("timeout", &timeout_ms)
            .append_pair("url", DELAY_TEST_URL);
        let response = self
            .client()
            .map_err(|_| AppError::ControllerUnavailable)?
            .get(endpoint)
            .bearer_auth(&self.secret)
            .timeout(timeout + Duration::from_secs(1))
            .send()
            .map_err(|error| {
                if error.is_timeout() {
                    AppError::DelayTestTimeout
                } else {
                    AppError::ControllerUnavailable
                }
            })?;
        match response.status().as_u16() {
            404 => return Err(AppError::ProxyNodeNotFound),
            408 | 504 => return Err(AppError::DelayTestTimeout),
            _ if !response.status().is_success() => return Err(AppError::ControllerUnavailable),
            _ => {}
        }

        let result = response
            .json::<DelayResponse>()
            .map_err(|_| AppError::ControllerUnavailable)?;
        Ok(DelayResult {
            delay_ms: result.delay,
        })
    }

    fn runtime_mode(&self) -> Result<RuntimeMode, AppError> {
        let response = self
            .client()
            .map_err(|_| AppError::ControllerUnavailable)?
            .get(self.endpoint(&["configs"])?)
            .bearer_auth(&self.secret)
            .send()
            .map_err(|_| AppError::ControllerUnavailable)?;
        if !response.status().is_success() {
            return Err(AppError::ControllerUnavailable);
        }

        response
            .json::<RuntimeConfigResponse>()
            .map(|config| config.mode)
            .map_err(|_| AppError::InvalidRuntimeMode)
    }
}

#[allow(dead_code)]
fn group_kind(name: &str, proxy_type: &str) -> ProxyGroupKind {
    if name == "GLOBAL" {
        return ProxyGroupKind::Global;
    }

    match proxy_type.to_ascii_lowercase().as_str() {
        "selector" | "select" => ProxyGroupKind::Select,
        "urltest" | "url-test" => ProxyGroupKind::UrlTest,
        "fallback" => ProxyGroupKind::Fallback,
        "loadbalance" | "load-balance" => ProxyGroupKind::LoadBalance,
        _ => ProxyGroupKind::Other,
    }
}

fn encode_path_segment(segment: &str) -> String {
    let mut encoded = String::with_capacity(segment.len());
    for byte in segment.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(char::from(byte));
        } else {
            write!(&mut encoded, "%{byte:02X}").expect("writing to a string cannot fail");
        }
    }
    encoded
}

fn is_loopback(address: IpAddr) -> bool {
    address.is_loopback()
}

#[cfg(test)]
mod tests {
    use super::{
        append_bounded_output, classify_config_test_exit, is_transient_config_test_error,
        MihomoAdapter, RuntimeCoreAdapter, MAX_CONFIG_TEST_OUTPUT_BYTES,
    };
    use crate::{
        error::{AppError, CommandError},
        proxy::{ProxyAvailability, ProxyGroupKind, RuntimeMode},
    };
    use std::{
        fs,
        io::{Read, Write},
        net::TcpListener,
        path::PathBuf,
        process::{Child, Command, Stdio},
        sync::{Arc, Mutex},
        thread,
        time::{Duration, Instant, SystemTime, UNIX_EPOCH},
    };

    const PROXIES: &str = r#"{
        "proxies": {
            "Node A": {
                "type": "Shadowsocks",
                "alive": true,
                "history": [{"time": "2026-07-16T00:00:00Z", "delay": 42}],
                "server": "sensitive.example",
                "password": "do-not-leak"
            },
            "Node B": {"type": "Trojan", "alive": false, "history": []},
            "Select Group": {
                "type": "Selector",
                "all": ["Node A", "Node B"],
                "now": "Node A"
            },
            "Auto": {"type": "URLTest", "all": ["Node A"], "now": "Node A"},
            "Fallback": {"type": "Fallback", "all": ["Node A"], "now": "Node A"},
            "Balance": {"type": "LoadBalance", "all": ["Node A"], "now": "Node A"},
            "Mystery": {"type": "FutureGroup", "all": ["Node A"], "now": "Node A"},
            "GLOBAL": {"type": "Selector", "all": ["Node A"], "now": "Node A"}
        }
    }"#;

    #[test]
    fn classifies_configuration_check_outcomes() {
        assert!(classify_config_test_exit(Some(0), b"").is_ok());
        assert!(matches!(
            classify_config_test_exit(Some(1), b"level=fatal msg=invalid"),
            Err(AppError::CoreConfigTestFailed(detail)) if detail.contains("invalid")
        ));
        assert!(matches!(
            classify_config_test_exit(None, b""),
            Err(AppError::CoreConfigTestProcessFailed)
        ));
    }

    #[test]
    fn configuration_check_output_keeps_the_bounded_tail() {
        let mut output = vec![b'a'; MAX_CONFIG_TEST_OUTPUT_BYTES];
        append_bounded_output(&mut output, b"fatal detail");

        assert_eq!(output.len(), MAX_CONFIG_TEST_OUTPUT_BYTES);
        assert!(output.ends_with(b"fatal detail"));
    }

    #[test]
    fn retries_only_transient_configuration_check_failures() {
        assert!(is_transient_config_test_error(
            &AppError::CoreConfigTestLaunchFailed
        ));
        assert!(is_transient_config_test_error(
            &AppError::CoreConfigTestTimeout
        ));
        assert!(is_transient_config_test_error(
            &AppError::CoreConfigTestProcessFailed
        ));
        assert!(!is_transient_config_test_error(
            &AppError::CoreConfigTestFailed("invalid".to_string())
        ));
    }

    fn config_path() -> PathBuf {
        std::env::temp_dir()
            .join(format!(
                "clasht-runtime-config-{}-{}",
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

    #[test]
    fn maps_proxy_groups_without_exposing_controller_fields() {
        let (adapter, _, server) = mock_adapter(vec![(200, PROXIES)]);
        let groups = adapter.proxy_groups().unwrap();
        server.join().unwrap();

        assert_eq!(groups.len(), 6);
        assert_eq!(
            groups
                .iter()
                .find(|group| group.name == "Select Group")
                .unwrap()
                .kind,
            ProxyGroupKind::Select
        );
        assert_eq!(
            groups
                .iter()
                .find(|group| group.name == "Auto")
                .unwrap()
                .kind,
            ProxyGroupKind::UrlTest
        );
        assert_eq!(
            groups
                .iter()
                .find(|group| group.name == "Fallback")
                .unwrap()
                .kind,
            ProxyGroupKind::Fallback
        );
        assert_eq!(
            groups
                .iter()
                .find(|group| group.name == "Balance")
                .unwrap()
                .kind,
            ProxyGroupKind::LoadBalance
        );
        assert_eq!(
            groups
                .iter()
                .find(|group| group.name == "GLOBAL")
                .unwrap()
                .kind,
            ProxyGroupKind::Global
        );
        assert_eq!(
            groups
                .iter()
                .find(|group| group.name == "Mystery")
                .unwrap()
                .kind,
            ProxyGroupKind::Other
        );

        let select = groups
            .iter()
            .find(|group| group.name == "Select Group")
            .unwrap();
        assert!(select.selectable);
        assert_eq!(select.nodes[0].delay_ms, Some(42));
        assert_eq!(select.nodes[0].availability, ProxyAvailability::Available);
        assert_eq!(select.nodes[1].availability, ProxyAvailability::Failed);

        let public_json = serde_json::to_string(&groups).unwrap();
        assert!(!public_json.contains("sensitive.example"));
        assert!(!public_json.contains("do-not-leak"));
        assert!(!public_json.contains("server"));
        assert!(!public_json.contains("password"));
    }

    #[test]
    fn encodes_proxy_path_segments_and_confirms_selection() {
        let group = "Group /?#[]";
        let initial = selection_catalog(group, "Old Node");
        let confirmed = selection_catalog(group, "Node A");
        let (adapter, requests, server) =
            mock_adapter(vec![(200, &initial), (204, ""), (200, &confirmed)]);

        adapter.select_proxy(group, "Node A").unwrap();
        server.join().unwrap();

        let requests = requests.lock().unwrap();
        assert!(
            requests[1].starts_with("PUT /proxies/Group%20%2F%3F%23%5B%5D "),
            "captured requests: {requests:?}"
        );
        assert!(!requests[1].contains("Group /?#[]"));
    }

    #[test]
    fn rejects_manual_selection_for_automatic_groups() {
        let (adapter, _, server) = mock_adapter(vec![(200, PROXIES)]);
        let error = adapter.select_proxy("Auto", "Node A").unwrap_err();
        server.join().unwrap();

        assert!(matches!(error, AppError::ProxyGroupNotSelectable));
    }

    #[test]
    fn reads_modes_and_classifies_delay_results() {
        let (adapter, _, server) = mock_adapter(vec![(200, r#"{"mode":"global"}"#)]);
        assert_eq!(adapter.runtime_mode().unwrap(), RuntimeMode::Global);
        server.join().unwrap();

        let (adapter, requests, server) = mock_adapter(vec![(200, r#"{"delay":87}"#)]);
        let result = adapter
            .delay_test("Node / A", Duration::from_secs(5))
            .unwrap();
        server.join().unwrap();
        assert_eq!(result.delay_ms, 87);
        let request = &requests.lock().unwrap()[0];
        assert!(request.starts_with("GET /proxies/Node%20%2F%20A/delay?"));
        assert!(request.contains("timeout=5000"));
        assert!(request.contains("url=https%3A%2F%2Fwww.gstatic.com%2Fgenerate_204"));

        let (adapter, _, server) = mock_adapter(vec![(504, "upstream details are private")]);
        let error = adapter
            .delay_test("Node A", Duration::from_secs(5))
            .unwrap_err();
        server.join().unwrap();
        assert!(matches!(error, AppError::DelayTestTimeout));
    }

    #[test]
    fn controller_error_bodies_do_not_cross_the_command_boundary() {
        let marker = "secret-controller-response";
        let (adapter, _, server) = mock_adapter(vec![(500, marker)]);
        let error = CommandError::from(adapter.proxy_groups().unwrap_err());
        server.join().unwrap();

        assert_eq!(error.code, "controller_unavailable");
        assert!(!error.message.contains(marker));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn fixed_mihomo_matches_proxy_mode_and_selection_contracts() {
        struct ChildGuard(Child);
        impl Drop for ChildGuard {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }

        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let binary = manifest_dir
            .join("binaries")
            .join("mihomo-x86_64-pc-windows-msvc.exe");
        let runtime = config_path().parent().unwrap().to_path_buf();
        fs::create_dir_all(&runtime).unwrap();
        let controller_port = available_port();
        let mixed_port = available_port();
        let secret = "stage-3-controller-contract";
        let config = include_str!("../../tests/fixtures/stage3/controller-contracts.yaml")
            .replace("__MIXED_PORT__", &mixed_port.to_string())
            .replace("__CONTROLLER_PORT__", &controller_port.to_string())
            .replace("__SECRET__", secret);
        let config_path = runtime.join("active.yaml");
        fs::write(&config_path, config).unwrap();
        let adapter = MihomoAdapter::from_config(&config_path, secret).unwrap();

        let child = Command::new(binary)
            .args(["-d", runtime.to_str().unwrap(), "-f"])
            .arg(&config_path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let guard = ChildGuard(child);
        let deadline = Instant::now() + Duration::from_secs(5);
        while adapter.health().is_err() {
            assert!(Instant::now() < deadline, "mihomo did not become healthy");
            thread::sleep(Duration::from_millis(50));
        }

        use tungstenite::client::IntoClientRequest as _;
        let mut request = adapter
            .websocket_request("connections")
            .unwrap()
            .into_client_request()
            .unwrap();
        request.headers_mut().insert(
            "Authorization",
            tungstenite::http::HeaderValue::from_str(&format!("Bearer {secret}")).unwrap(),
        );
        let (mut socket, _) = tungstenite::connect(request).unwrap();
        let message = socket.read().unwrap().into_text().unwrap();
        let snapshot: serde_json::Value = serde_json::from_str(&message).unwrap();
        assert!(snapshot["connections"].is_array() || snapshot["connections"].is_null());
        socket.close(None).unwrap();
        assert!(adapter.connection_ids().unwrap().is_empty());
        adapter.close_connection(None).unwrap();

        let groups = adapter.proxy_groups().unwrap();
        for (name, kind) in [
            ("Select Group", ProxyGroupKind::Select),
            ("Automatic", ProxyGroupKind::UrlTest),
            ("Failover", ProxyGroupKind::Fallback),
            ("Balanced", ProxyGroupKind::LoadBalance),
            ("GLOBAL", ProxyGroupKind::Global),
        ] {
            assert_eq!(
                groups.iter().find(|group| group.name == name).unwrap().kind,
                kind
            );
        }
        assert_eq!(adapter.runtime_mode().unwrap(), RuntimeMode::Rule);
        adapter.select_proxy("Select Group", "REJECT").unwrap();

        drop(guard);
        fs::remove_dir_all(runtime).unwrap();
    }

    fn selection_catalog(group: &str, current: &str) -> String {
        serde_json::json!({
            "proxies": {
                "Node A": {"type": "Shadowsocks", "alive": true, "history": []},
                "Old Node": {"type": "Shadowsocks", "alive": true, "history": []},
                group: {"type": "Selector", "all": ["Node A", "Old Node"], "now": current}
            }
        })
        .to_string()
    }

    fn mock_adapter(
        responses: Vec<(u16, &str)>,
    ) -> (
        MihomoAdapter,
        Arc<Mutex<Vec<String>>>,
        thread::JoinHandle<()>,
    ) {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let address = listener.local_addr().unwrap();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let captured = Arc::clone(&requests);
        let responses = responses
            .into_iter()
            .map(|(status, body)| (status, body.to_string()))
            .collect::<Vec<_>>();
        let server = thread::spawn(move || {
            for (status, body) in responses {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buffer = [0_u8; 8192];
                let size = stream.read(&mut buffer).unwrap();
                let request = String::from_utf8_lossy(&buffer[..size]);
                captured
                    .lock()
                    .unwrap()
                    .push(request.lines().next().unwrap().to_string());
                let reason = if status == 204 { "No Content" } else { "OK" };
                write!(
                    stream,
                    "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });

        (
            MihomoAdapter {
                controller_url: format!("http://{address}"),
                secret: "test-secret".to_string(),
            },
            requests,
            server,
        )
    }

    fn available_port() -> u16 {
        TcpListener::bind(("127.0.0.1", 0))
            .unwrap()
            .local_addr()
            .unwrap()
            .port()
    }
}
#[test]
fn monitoring_websocket_paths_are_fixed() {
    let adapter = MihomoAdapter {
        controller_url: "http://127.0.0.1:9090".to_string(),
        secret: "private".to_string(),
    };
    assert_eq!(
        adapter.websocket_request("traffic").unwrap(),
        "ws://127.0.0.1:9090/traffic"
    );
    assert!(adapter.websocket_request("arbitrary").is_err());
    assert!(!adapter
        .websocket_request("traffic")
        .unwrap()
        .contains("private"));
}
