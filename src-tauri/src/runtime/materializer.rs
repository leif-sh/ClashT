use std::{fs, path::Path};

use serde_yaml_ng::{Mapping, Value};

use crate::{
    error::AppError, profile::storage::atomic_write, proxy::RuntimeMode, runtime::NetworkSettings,
};

const MIXED_PORT: u16 = 7890;
const CONTROLLER_PORT: u16 = 9090;

pub(crate) struct RuntimeMaterializer;

impl RuntimeMaterializer {
    pub(crate) fn materialize(
        generated_path: &Path,
        candidate_path: &Path,
        settings: &NetworkSettings,
        controller_secret: &str,
    ) -> Result<(), AppError> {
        if !settings.validate() || controller_secret.is_empty() {
            return Err(AppError::InvalidNetworkSettings);
        }
        let bytes = fs::read(generated_path)?;
        let mut document: Value =
            serde_yaml_ng::from_slice(&bytes).map_err(|_| AppError::InvalidRuntimeConfig)?;
        let root = document
            .as_mapping_mut()
            .ok_or(AppError::InvalidRuntimeConfig)?;
        if root.is_empty() {
            return Err(AppError::InvalidRuntimeConfig);
        }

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
        insert(root, "secret", Value::String(controller_secret.into()));
        insert(
            root,
            "mode",
            Value::String(
                match settings.mode {
                    RuntimeMode::Rule => "rule",
                    RuntimeMode::Global => "global",
                    RuntimeMode::Direct => "direct",
                }
                .into(),
            ),
        );
        insert(root, "allow-lan", Value::Bool(settings.allow_lan));
        insert(
            root,
            "bind-address",
            Value::String(if settings.allow_lan { "*" } else { "127.0.0.1" }.into()),
        );

        let bytes = serde_yaml_ng::to_string(&document)
            .map_err(|_| AppError::InvalidRuntimeConfig)?
            .into_bytes();
        atomic_write(candidate_path, &bytes)
    }
}

fn insert(mapping: &mut Mapping, key: &str, value: Value) {
    mapping.insert(Value::String(key.into()), value);
}

#[cfg(test)]
mod tests {
    use super::RuntimeMaterializer;
    use crate::{proxy::RuntimeMode, runtime::NetworkSettings};
    use std::fs;
    #[cfg(target_os = "windows")]
    use std::process::{Command, Stdio};
    use tempfile::tempdir;

    #[test]
    fn managed_runtime_fields_win_over_profile_values() {
        let root = tempdir().unwrap();
        let generated = root.path().join("generated.yaml");
        let candidate = root.path().join("candidate-active.yaml");
        fs::write(
            &generated,
            "mixed-port: 1\nsocks-port: 2\nmode: direct\nallow-lan: false\nbind-address: 0.0.0.0\nexternal-controller: 0.0.0.0:1\nsecret: hostile\nrules: [MATCH,DIRECT]\n",
        )
        .unwrap();
        let settings = NetworkSettings {
            mode: RuntimeMode::Global,
            allow_lan: true,
            ..NetworkSettings::default()
        };

        RuntimeMaterializer::materialize(&generated, &candidate, &settings, "expected").unwrap();
        let value: serde_yaml_ng::Value =
            serde_yaml_ng::from_slice(&fs::read(candidate).unwrap()).unwrap();
        assert_eq!(value["mixed-port"].as_u64(), Some(7890));
        assert!(value["socks-port"].is_null());
        assert_eq!(value["mode"].as_str(), Some("global"));
        assert_eq!(value["allow-lan"].as_bool(), Some(true));
        assert_eq!(value["bind-address"].as_str(), Some("*"));
        assert_eq!(
            value["external-controller"].as_str(),
            Some("127.0.0.1:9090")
        );
        assert_eq!(value["secret"].as_str(), Some("expected"));
    }

    #[test]
    fn loopback_binding_is_restored_when_lan_is_disabled() {
        let root = tempdir().unwrap();
        let generated = root.path().join("generated.yaml");
        let candidate = root.path().join("candidate-active.yaml");
        fs::write(&generated, "rules:\n  - MATCH,DIRECT\n").unwrap();

        RuntimeMaterializer::materialize(
            &generated,
            &candidate,
            &NetworkSettings::default(),
            "expected",
        )
        .unwrap();
        let text = fs::read_to_string(candidate).unwrap();
        assert!(text.contains("bind-address: 127.0.0.1"));
        assert!(text.contains("allow-lan: false"));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn every_mode_and_lan_combination_passes_fixed_mihomo_validation() {
        let root = tempdir().unwrap();
        let generated = root.path().join("generated.yaml");
        fs::write(&generated, "rules:\n  - MATCH,DIRECT\n").unwrap();
        let binary = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("binaries")
            .join("mihomo-x86_64-pc-windows-msvc.exe");

        for mode in [RuntimeMode::Rule, RuntimeMode::Global, RuntimeMode::Direct] {
            for allow_lan in [false, true] {
                let settings = NetworkSettings {
                    mode,
                    allow_lan,
                    ..NetworkSettings::default()
                };
                let candidate = root
                    .path()
                    .join(format!("candidate-{mode:?}-{allow_lan}.yaml"));
                RuntimeMaterializer::materialize(
                    &generated,
                    &candidate,
                    &settings,
                    "validation-secret",
                )
                .unwrap();
                let output = Command::new(&binary)
                    .args(["-t", "-d", root.path().to_str().unwrap(), "-f"])
                    .arg(&candidate)
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .output()
                    .unwrap();
                assert!(
                    output.status.success(),
                    "failed for {mode:?}, allow_lan={allow_lan}: {} {}",
                    String::from_utf8_lossy(&output.stdout),
                    String::from_utf8_lossy(&output.stderr)
                );
            }
        }
    }
}
