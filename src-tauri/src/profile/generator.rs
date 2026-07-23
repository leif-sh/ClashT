use std::fmt;

use serde_yaml_ng::{Mapping, Value};
use sha2::{Digest, Sha256};

use crate::error::AppError;

const MIXED_PORT: u16 = 7890;
const CONTROLLER_PORT: u16 = 9090;

#[derive(Eq, PartialEq)]
pub(crate) struct GeneratedConfig {
    pub(crate) bytes: Vec<u8>,
    pub(crate) hash: String,
}

impl fmt::Debug for GeneratedConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("GeneratedConfig")
            .field("bytes", &format_args!("[{} bytes]", self.bytes.len()))
            .field("hash", &self.hash)
            .finish()
    }
}

pub(crate) struct ConfigGenerator;

impl ConfigGenerator {
    // 安全字段必须在保留订阅未知字段之后最后覆盖，避免外部 YAML 改变监听范围或控制端认证。
    pub(crate) fn generate(
        source: &[u8],
        controller_secret: &str,
    ) -> Result<GeneratedConfig, AppError> {
        let mut document: Value =
            serde_yaml_ng::from_slice(source).map_err(|_| AppError::InvalidProfileYaml)?;
        let root = document
            .as_mapping_mut()
            .ok_or(AppError::InvalidProfileYaml)?;
        if root.is_empty() {
            return Err(AppError::InvalidProfileYaml);
        }
        let proxies = Value::String("proxies".to_owned());
        let proxy_providers = Value::String("proxy-providers".to_owned());
        if !root.contains_key(&proxies) && !root.contains_key(&proxy_providers) {
            return Err(AppError::InvalidProfileYaml);
        }

        remove_managed_ports(root);
        insert(root, "mixed-port", Value::Number(MIXED_PORT.into()));
        insert(
            root,
            "external-controller",
            Value::String(format!("127.0.0.1:{CONTROLLER_PORT}")),
        );
        insert(root, "secret", Value::String(controller_secret.to_owned()));
        insert(root, "allow-lan", Value::Bool(false));
        insert(root, "bind-address", Value::String("127.0.0.1".to_owned()));
        disable_tun(root);

        let text = serde_yaml_ng::to_string(&document).map_err(|_| AppError::InvalidProfileYaml)?;
        let bytes = text.into_bytes();
        let hash = sha256_hex(&bytes);
        Ok(GeneratedConfig { bytes, hash })
    }
}

fn remove_managed_ports(root: &mut Mapping) {
    for key in [
        "port",
        "socks-port",
        "redir-port",
        "tproxy-port",
        "mixed-port",
    ] {
        root.remove(Value::String(key.to_owned()));
    }
}

fn disable_tun(root: &mut Mapping) {
    // Profile 层不保留任何订阅提供的特权 TUN 字段；运行时会根据本地设置从空白映射重建。
    let mut tun = Mapping::new();
    insert(&mut tun, "enable", Value::Bool(false));
    root.insert(Value::String("tun".to_owned()), Value::Mapping(tun));
}

fn insert(mapping: &mut Mapping, key: &str, value: Value) {
    mapping.insert(Value::String(key.to_owned()), value);
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::ConfigGenerator;
    use crate::error::AppError;
    use serde_yaml_ng::Value;
    #[cfg(target_os = "windows")]
    use std::{
        fs,
        path::PathBuf,
        process::{Command, Stdio},
    };
    #[cfg(target_os = "windows")]
    use tempfile::tempdir;

    #[test]
    fn rejects_invalid_empty_and_non_mapping_yaml() {
        for source in [
            b"broken: [".as_slice(),
            b"{}".as_slice(),
            b"- item".as_slice(),
            b"rules:\n  - MATCH,DIRECT".as_slice(),
        ] {
            assert!(matches!(
                ConfigGenerator::generate(source, "secret").unwrap_err(),
                AppError::InvalidProfileYaml
            ));
        }
    }

    #[test]
    fn overwrites_security_fields_and_preserves_unknown_fields() {
        let generated = ConfigGenerator::generate(
            br#"
mixed-port: 1000
socks-port: 1001
external-controller: 0.0.0.0:1234
secret: attacker
allow-lan: true
bind-address: "*"
tun:
  enable: true
  stack: system
geodata-mode: true
proxies: []
rules:
  - MATCH,DIRECT
"#,
            "managed-secret",
        )
        .unwrap();
        let value: Value = serde_yaml_ng::from_slice(&generated.bytes).unwrap();
        let root = value.as_mapping().unwrap();

        assert_eq!(root["mixed-port"].as_u64(), Some(7890));
        assert!(root.get("socks-port").is_none());
        assert_eq!(root["external-controller"].as_str(), Some("127.0.0.1:9090"));
        assert_eq!(root["secret"].as_str(), Some("managed-secret"));
        assert_eq!(root["allow-lan"].as_bool(), Some(false));
        assert_eq!(root["bind-address"].as_str(), Some("127.0.0.1"));
        assert_eq!(root["tun"]["enable"].as_bool(), Some(false));
        assert!(root["tun"]["stack"].is_null());
        assert_eq!(root["geodata-mode"].as_bool(), Some(true));
    }

    #[test]
    fn produces_a_stable_hash_for_the_same_input() {
        let source = b"proxies: []\nrules:\n  - MATCH,DIRECT\n";

        let first = ConfigGenerator::generate(source, "secret").unwrap();
        let second = ConfigGenerator::generate(source, "secret").unwrap();

        assert_eq!(first, second);
        assert_eq!(first.hash.len(), 64);
        assert!(!format!("{first:?}").contains("MATCH"));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn generated_config_passes_the_fixed_mihomo_test() {
        let generated = ConfigGenerator::generate(
            b"mode: rule\nproxies: []\nproxy-groups: []\nrules:\n  - MATCH,DIRECT\n",
            "managed-secret",
        )
        .unwrap();
        let runtime = tempdir().unwrap();
        let config = runtime.path().join("generated.yaml");
        fs::write(&config, generated.bytes).unwrap();
        let binary = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("binaries")
            .join("mihomo-x86_64-pc-windows-msvc.exe");

        let status = Command::new(binary)
            .args(["-t", "-d", runtime.path().to_str().unwrap(), "-f"])
            .arg(config)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .unwrap();

        assert!(status.success());
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn deidentified_stage_two_samples_pass_the_fixed_mihomo_test() {
        let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join("stage2");
        let binary = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("binaries")
            .join("mihomo-x86_64-pc-windows-msvc.exe");

        for name in [
            "minimal-rule.yaml",
            "select-group.yaml",
            "dns-and-http.yaml",
        ] {
            let generated =
                ConfigGenerator::generate(&fs::read(fixtures.join(name)).unwrap(), "sample-secret")
                    .unwrap();
            let runtime = tempdir().unwrap();
            let config = runtime.path().join("generated.yaml");
            fs::write(&config, generated.bytes).unwrap();
            let status = Command::new(&binary)
                .args(["-t", "-d", runtime.path().to_str().unwrap(), "-f"])
                .arg(config)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .unwrap();
            assert!(status.success(), "fixture {name} was rejected");
        }
    }
}
