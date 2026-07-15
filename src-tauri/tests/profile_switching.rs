#![cfg(target_os = "windows")]

use std::{
    fs,
    net::TcpListener,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use reqwest::blocking::Client;

struct ChildGuard(Child);

impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn running_sidecar_hot_reloads_and_restores_the_previous_active_config() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let binary = manifest_dir
        .join("binaries")
        .join("mihomo-x86_64-pc-windows-msvc.exe");
    let runtime = std::env::temp_dir().join(format!(
        "clasht-profile-switch-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&runtime).unwrap();

    let secret = "profile-switch-contract-secret";
    let controller_port = available_port();
    let old_port = available_port();
    let target_port = available_port();
    let active = runtime.join("active.yaml");
    let old_config = config(controller_port, old_port, secret);
    let target_config = config(controller_port, target_port, secret);
    fs::write(&active, &old_config).unwrap();

    let child = Command::new(binary)
        .args(["-d", runtime.to_str().unwrap(), "-f"])
        .arg(&active)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let guard = ChildGuard(child);
    let client = Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(2))
        .build()
        .unwrap();
    let controller = format!("http://127.0.0.1:{controller_port}");
    wait_until_healthy(&client, &controller, secret);

    fs::write(&active, &target_config).unwrap();
    reload(&client, &controller, secret, &active);
    assert_eq!(mixed_port(&client, &controller, secret), target_port);

    fs::write(&active, &old_config).unwrap();
    reload(&client, &controller, secret, &active);
    assert_eq!(mixed_port(&client, &controller, secret), old_port);

    drop(guard);
    fs::remove_dir_all(runtime).unwrap();
}

fn config(controller_port: u16, mixed_port: u16, secret: &str) -> String {
    format!(
        "mixed-port: {mixed_port}\nexternal-controller: 127.0.0.1:{controller_port}\nsecret: {secret}\nmode: rule\nrules:\n  - MATCH,DIRECT\n"
    )
}

fn reload(client: &Client, controller: &str, secret: &str, path: &Path) {
    let response = client
        .put(format!("{controller}/configs?force=true"))
        .bearer_auth(secret)
        .json(&serde_json::json!({ "path": path.display().to_string() }))
        .send()
        .unwrap();
    assert!(response.status().is_success());
}

fn mixed_port(client: &Client, controller: &str, secret: &str) -> u16 {
    client
        .get(format!("{controller}/configs"))
        .bearer_auth(secret)
        .send()
        .unwrap()
        .json::<serde_json::Value>()
        .unwrap()["mixed-port"]
        .as_u64()
        .unwrap() as u16
}

fn wait_until_healthy(client: &Client, controller: &str, secret: &str) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if client
            .get(format!("{controller}/version"))
            .bearer_auth(secret)
            .send()
            .is_ok_and(|response| response.status().is_success())
        {
            return;
        }
        assert!(Instant::now() < deadline, "mihomo did not become healthy");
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
