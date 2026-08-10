use clasht_tun_protocol::MAX_FRAME_BYTES;
use serde_yaml_ng::{Mapping, Value};
use sha2::{Digest, Sha256};
use thiserror::Error;
use url::Url;

const MIXED_PORT: u16 = 7890;
const CONTROLLER_PORT: u16 = 9090;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ValidatedConfig {
    pub bytes: Vec<u8>,
    pub sha256: [u8; 32],
}

#[derive(Clone, Debug, Eq, Error, PartialEq)]
pub enum CoreConfigError {
    #[error("TUN configuration exceeds the protocol limit")]
    ConfigTooLarge,
    #[error("TUN configuration hash does not match the authenticated request")]
    HashMismatch,
    #[error("TUN configuration is not a supported YAML mapping")]
    InvalidYaml,
    #[error("TUN configuration contains an invalid managed field")]
    InvalidManagedField,
}

pub fn harden_tun_config(
    source: &[u8],
    expected_sha256: [u8; 32],
) -> Result<ValidatedConfig, CoreConfigError> {
    if source.len() > MAX_FRAME_BYTES {
        return Err(CoreConfigError::ConfigTooLarge);
    }
    let actual_sha256: [u8; 32] = Sha256::digest(source).into();
    if actual_sha256 != expected_sha256 {
        return Err(CoreConfigError::HashMismatch);
    }
    let mut document: Value =
        serde_yaml_ng::from_slice(source).map_err(|_| CoreConfigError::InvalidYaml)?;
    let root = document
        .as_mapping_mut()
        .filter(|root| !root.is_empty())
        .ok_or(CoreConfigError::InvalidYaml)?;

    let strict_route = optional_bool(
        root.get(Value::String("tun".into()))
            .and_then(Value::as_mapping)
            .and_then(|tun| tun.get(Value::String("strict-route".into()))),
    )?;
    let allow_lan = optional_bool(root.get(Value::String("allow-lan".into())))?;
    let secret_is_valid = root
        .get(Value::String("secret".into()))
        .and_then(Value::as_str)
        .is_some_and(|secret| !secret.is_empty());
    if !secret_is_valid {
        return Err(CoreConfigError::InvalidManagedField);
    }

    // 服务不信任客户端生成的监听地址、端口和 TUN 子字段；这里只提取两个布尔意图，再整体重建特权字段。
    for key in [
        "port",
        "socks-port",
        "redir-port",
        "tproxy-port",
        "mixed-port",
    ] {
        root.remove(Value::String(key.into()));
    }
    insert(root, "mixed-port", Value::Number(MIXED_PORT.into()));
    insert(
        root,
        "external-controller",
        Value::String(format!("127.0.0.1:{CONTROLLER_PORT}")),
    );
    insert(root, "allow-lan", Value::Bool(allow_lan));
    insert(
        root,
        "bind-address",
        Value::String(if allow_lan { "*" } else { "127.0.0.1" }.into()),
    );
    root.insert(
        Value::String("tun".into()),
        Value::Mapping(fixed_tun_mapping(strict_route)),
    );
    harden_dns_mapping(root)?;

    let bytes = serde_yaml_ng::to_string(&document)
        .map_err(|_| CoreConfigError::InvalidYaml)?
        .into_bytes();
    if bytes.len() > MAX_FRAME_BYTES {
        return Err(CoreConfigError::ConfigTooLarge);
    }
    Ok(ValidatedConfig {
        sha256: Sha256::digest(&bytes).into(),
        bytes,
    })
}

fn harden_dns_mapping(root: &mut Mapping) -> Result<(), CoreConfigError> {
    let key = Value::String("dns".into());
    let mut dns = match root.remove(&key) {
        Some(Value::Mapping(dns)) => dns,
        Some(_) => return Err(CoreConfigError::InvalidManagedField),
        None => Mapping::new(),
    };
    for field in [
        "default-nameserver",
        "proxy-server-nameserver",
        "direct-nameserver",
        "nameserver",
    ] {
        if let Some(value) = dns.get(Value::String(field.into())) {
            let servers = value.as_sequence().ok_or(CoreConfigError::InvalidManagedField)?;
            if servers.is_empty()
                || servers.len() > 8
                || servers.iter().any(|value| {
                    value
                        .as_str()
                        .is_none_or(|endpoint| !valid_dns_endpoint(endpoint))
                })
            {
                return Err(CoreConfigError::InvalidManagedField);
            }
        }
    }
    if !dns.contains_key(Value::String("default-nameserver".into())) {
        insert(
            &mut dns,
            "default-nameserver",
            Value::Sequence(vec![Value::String("223.5.5.5".into())]),
        );
    }
    if !dns.contains_key(Value::String("nameserver".into())) {
        insert(
            &mut dns,
            "nameserver",
            Value::Sequence(vec![Value::String(
                "https://1.1.1.1/dns-query".into(),
            )]),
        );
    }
    insert(&mut dns, "enable", Value::Bool(true));
    insert(&mut dns, "prefer-h3", Value::Bool(false));
    insert(&mut dns, "use-hosts", Value::Bool(true));
    insert(&mut dns, "use-system-hosts", Value::Bool(true));
    insert(&mut dns, "fake-ip-range", Value::String("198.18.0.1/16".into()));
    root.insert(key, Value::Mapping(dns));
    Ok(())
}

fn valid_dns_endpoint(endpoint: &str) -> bool {
    if endpoint.is_empty() || endpoint.len() > 512 || endpoint.chars().any(char::is_control) {
        return false;
    }
    if !endpoint.contains("://") {
        return endpoint.parse::<std::net::IpAddr>().is_ok()
            || endpoint.parse::<std::net::SocketAddr>().is_ok();
    }
    let Ok(url) = Url::parse(endpoint) else {
        return false;
    };
    if !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || url.query().is_some_and(|query| query.len() > 256)
    {
        return false;
    }
    match url.scheme() {
        "https" => url.host().is_some() && !url.path().is_empty(),
        "tls" => url.host().is_some(),
        "udp" | "tcp" => url
            .host_str()
            .is_some_and(|host| host.parse::<std::net::IpAddr>().is_ok()),
        _ => false,
    }
}

fn fixed_tun_mapping(strict_route: bool) -> Mapping {
    let mut tun = Mapping::new();
    insert(&mut tun, "enable", Value::Bool(true));
    insert(&mut tun, "stack", Value::String("mixed".into()));
    insert(&mut tun, "auto-route", Value::Bool(true));
    insert(&mut tun, "auto-detect-interface", Value::Bool(true));
    insert(&mut tun, "strict-route", Value::Bool(strict_route));
    insert(
        &mut tun,
        "dns-hijack",
        Value::Sequence(vec![
            Value::String("any:53".into()),
            Value::String("tcp://any:53".into()),
        ]),
    );
    tun
}

fn insert(mapping: &mut Mapping, key: &str, value: Value) {
    mapping.insert(Value::String(key.into()), value);
}

fn optional_bool(value: Option<&Value>) -> Result<bool, CoreConfigError> {
    match value {
        None => Ok(false),
        Some(Value::Bool(value)) => Ok(*value),
        Some(_) => Err(CoreConfigError::InvalidManagedField),
    }
}

#[cfg(test)]
mod tests {
    use sha2::{Digest, Sha256};

    use super::{harden_tun_config, CoreConfigError};

    #[test]
    fn rejects_oversized_or_hash_mismatched_config_before_yaml_parsing() {
        let oversized = vec![b'a'; clasht_tun_protocol::MAX_FRAME_BYTES + 1];
        assert_eq!(
            harden_tun_config(&oversized, Sha256::digest(&oversized).into()),
            Err(CoreConfigError::ConfigTooLarge)
        );
        assert_eq!(
            harden_tun_config(b"rules: []", [0_u8; 32]),
            Err(CoreConfigError::HashMismatch)
        );
    }

    #[test]
    fn service_replaces_every_privileged_tun_field() {
        let source = br#"
secret: controller-secret
allow-lan: false
external-controller: 0.0.0.0:1
tun:
  enable: false
  device: attacker
  stack: system
  mtu: 1
  auto-route: false
  strict-route: true
  route-address: [0.0.0.0/0]
rules: [MATCH,DIRECT]
"#;
        let hardened = harden_tun_config(source, Sha256::digest(source).into()).unwrap();
        let value: serde_yaml_ng::Value = serde_yaml_ng::from_slice(&hardened.bytes).unwrap();
        assert_eq!(
            value["external-controller"].as_str(),
            Some("127.0.0.1:9090")
        );
        assert_eq!(value["tun"]["enable"].as_bool(), Some(true));
        assert_eq!(value["tun"]["stack"].as_str(), Some("mixed"));
        assert_eq!(value["tun"]["auto-route"].as_bool(), Some(true));
        assert_eq!(value["tun"]["auto-detect-interface"].as_bool(), Some(true));
        assert_eq!(value["tun"]["strict-route"].as_bool(), Some(true));
        assert!(value["tun"]["device"].is_null());
        assert!(value["tun"]["mtu"].is_null());
        assert!(value["tun"]["route-address"].is_null());
        assert_eq!(value["dns"]["enable"].as_bool(), Some(true));
        assert_eq!(value["dns"]["prefer-h3"].as_bool(), Some(false));
        assert_eq!(
            value["dns"]["fake-ip-range"].as_str(),
            Some("198.18.0.1/16")
        );
    }

    #[test]
    fn service_rejects_invalid_dns_endpoints_before_starting_the_core() {
        let source = b"secret: controller-secret\ndns:\n  nameserver: [http://127.0.0.1/admin]\nrules: [MATCH,DIRECT]\n";
        assert_eq!(
            harden_tun_config(source, Sha256::digest(source).into()),
            Err(CoreConfigError::InvalidManagedField)
        );
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn hardened_tun_config_passes_the_fixed_mihomo_test() {
        use std::{fs, path::PathBuf, process::Command};

        let source = b"secret: validation-secret\nrules:\n  - MATCH,DIRECT\n";
        let hardened = harden_tun_config(source, Sha256::digest(source).into()).unwrap();
        let root = tempfile::tempdir().unwrap();
        let config = root.path().join("tun.yaml");
        fs::write(&config, hardened.bytes).unwrap();
        let binary = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("src-tauri")
            .join("binaries")
            .join("mihomo-x86_64-pc-windows-msvc.exe");
        let status = Command::new(binary)
            .args(["-t", "-d", root.path().to_str().unwrap(), "-f"])
            .arg(config)
            .status()
            .unwrap();
        assert!(status.success());
    }
}
