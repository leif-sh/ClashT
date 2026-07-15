#![cfg(target_os = "windows")]

use std::{
    fs,
    net::TcpListener,
    path::PathBuf,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use reqwest::blocking::Client;

struct ChildGuard(Child);

impl ChildGuard {
    fn stop(mut self) {
        self.0.kill().expect("failed to stop mihomo");
        self.0.wait().expect("failed to reap mihomo");
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn sidecar_starts_with_loopback_controller_and_secret() {
    let secret = "stage-1-contract-secret";
    let (guard, runtime, client, version_url) = start_sidecar("contract", secret);
    let authorized = wait_until_healthy(&client, &version_url, secret);

    let version: serde_json::Value = authorized.json().unwrap();
    assert!(version.get("version").is_some());

    let unauthorized = client.get(version_url).send().unwrap();
    assert_eq!(unauthorized.status().as_u16(), 401);

    guard.stop();
    fs::remove_dir_all(runtime).unwrap();
}

#[test]
fn sidecar_survives_fifty_start_stop_cycles() {
    let client = Client::builder()
        .no_proxy()
        .timeout(Duration::from_millis(500))
        .build()
        .unwrap();

    for cycle in 1..=50 {
        let secret = format!("stage-1-stress-secret-{cycle}");
        let (guard, runtime, _, version_url) = start_sidecar(&format!("stress-{cycle}"), &secret);
        let response = wait_until_healthy(&client, &version_url, &secret);
        assert!(
            response.status().is_success(),
            "cycle {cycle}: controller health check failed"
        );
        guard.stop();
        fs::remove_dir_all(&runtime)
            .unwrap_or_else(|error| panic!("cycle {cycle}: failed to remove runtime: {error}"));
    }
}

#[test]
fn sidecar_accepts_valid_config_and_rejects_invalid_config() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let binary = manifest_dir
        .join("binaries")
        .join("mihomo-x86_64-pc-windows-msvc.exe");
    let runtime = std::env::temp_dir().join(format!(
        "clasht-mihomo-config-test-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&runtime).unwrap();

    let valid = runtime.join("valid.yaml");
    fs::write(
        &valid,
        "mixed-port: 7890\nexternal-controller: 127.0.0.1:9090\nsecret: test\nrules:\n  - MATCH,DIRECT\n",
    )
    .unwrap();
    let invalid = runtime.join("invalid.yaml");
    fs::write(&invalid, "proxies: [").unwrap();

    let valid_status = Command::new(&binary)
        .args(["-t", "-d", runtime.to_str().unwrap(), "-f"])
        .arg(&valid)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap();
    let invalid_status = Command::new(&binary)
        .args(["-t", "-d", runtime.to_str().unwrap(), "-f"])
        .arg(&invalid)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap();

    assert!(valid_status.success());
    assert!(!invalid_status.success());
    fs::remove_dir_all(runtime).unwrap();
}

fn start_sidecar(label: &str, secret: &str) -> (ChildGuard, PathBuf, Client, String) {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let binary = manifest_dir
        .join("binaries")
        .join("mihomo-x86_64-pc-windows-msvc.exe");
    assert!(binary.is_file(), "missing fixed mihomo x64 binary");

    let runtime = std::env::temp_dir().join(format!(
        "clasht-mihomo-{label}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&runtime).unwrap();

    let controller_port = available_port();
    let mixed_port = available_port();
    let config_path = runtime.join("config.json");
    let config = serde_json::json!({
        "mixed-port": mixed_port,
        "external-controller": format!("127.0.0.1:{controller_port}"),
        "secret": secret,
        "mode": "rule",
        "log-level": "warning",
        "ipv6": false,
        "proxies": [],
        "proxy-groups": [],
        "rules": ["MATCH,DIRECT"]
    });
    fs::write(&config_path, serde_json::to_vec_pretty(&config).unwrap()).unwrap();

    let child = Command::new(binary)
        .args(["-d", runtime.to_str().unwrap(), "-f"])
        .arg(&config_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let client = Client::builder()
        .no_proxy()
        .timeout(Duration::from_millis(500))
        .build()
        .unwrap();
    let version_url = format!("http://127.0.0.1:{controller_port}/version");
    (ChildGuard(child), runtime, client, version_url)
}

fn wait_until_healthy(
    client: &Client,
    version_url: &str,
    secret: &str,
) -> reqwest::blocking::Response {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Ok(response) = client.get(version_url).bearer_auth(secret).send() {
            if response.status().is_success() {
                return response;
            }
        }
        assert!(
            Instant::now() < deadline,
            "mihomo controller did not become healthy"
        );
        thread::sleep(Duration::from_millis(100));
    }
}

fn available_port() -> u16 {
    TcpListener::bind(("127.0.0.1", 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}
