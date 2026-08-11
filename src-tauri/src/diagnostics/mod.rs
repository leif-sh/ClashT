use std::{
    collections::HashMap,
    fs::{self, File},
    io::{Read, Write},
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Condvar, Mutex,
    },
    time::{Duration, Instant},
};

use chrono::{DateTime, Utc};
use serde::Serialize;
use sha2::{Digest, Sha256};
use uuid::Uuid;
use zip::{write::SimpleFileOptions, CompressionMethod, ZipArchive, ZipWriter};

use crate::{
    commands::tun::TunStatusDto, core::CoreStatus, error::AppError, monitoring::RouteTrafficDto,
    recovery::RecoveryRecordDto,
};

const MAX_BUNDLE_BYTES: usize = 5 * 1024 * 1024;

#[derive(Clone, Debug, Serialize)]
pub struct DiagnosticPreviewDto {
    pub included: Vec<&'static str>,
    pub excluded: Vec<&'static str>,
    pub maximum_size_bytes: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct DiagnosticExportTaskDto {
    pub task_id: Uuid,
}

#[derive(Clone, Debug, Serialize)]
pub struct DiagnosticProgressDto {
    pub task_id: Uuid,
    pub phase: &'static str,
    pub completed: u8,
    pub error_code: Option<&'static str>,
}

#[derive(Clone, Debug, Serialize)]
pub struct RoutingDiagnosticDto {
    pub schema_version: u16,
    pub routing_policy: &'static str,
    pub effective_core_mode: &'static str,
    pub capture_mode: &'static str,
    pub dns_policy: &'static str,
    pub dns_source: &'static str,
    pub active_bundle_version: Option<String>,
    pub previous_bundle_version: Option<String>,
    pub last_update_attempt: Option<DateTime<Utc>>,
    pub last_update_error: Option<String>,
    pub last_rollback_succeeded: Option<bool>,
    pub override_schema_version: u16,
    pub override_revision: u64,
    pub override_rule_count: usize,
    pub override_group_count: usize,
    pub override_validation_valid: bool,
    pub override_validation_issue_count: usize,
    pub chain_enabled_count: usize,
    pub chain_dialer_kind: Option<&'static str>,
    pub chain_exit_kind: Option<&'static str>,
    pub speed_test_kind: Option<&'static str>,
    pub speed_test_phase: Option<&'static str>,
    pub speed_test_elapsed_ms: Option<u64>,
    pub speed_test_transferred_bytes: Option<u64>,
    pub speed_test_error_code: Option<&'static str>,
}

pub struct DiagnosticStatusSnapshot {
    pub core: CoreStatus,
    pub tun: TunStatusDto,
    pub routing: RoutingDiagnosticDto,
    pub route_traffic: Option<RouteTrafficDto>,
}

pub struct DiagnosticExportRegistry {
    tasks: Mutex<HashMap<Uuid, Arc<AtomicBool>>>,
    changed: Condvar,
}

impl Default for DiagnosticExportRegistry {
    fn default() -> Self {
        Self {
            tasks: Mutex::new(HashMap::new()),
            changed: Condvar::new(),
        }
    }
}

impl DiagnosticExportRegistry {
    pub fn create(&self) -> Result<(Uuid, Arc<AtomicBool>), AppError> {
        let mut tasks = self.tasks.lock().map_err(|_| AppError::StateUnavailable)?;
        if !tasks.is_empty() {
            return Err(AppError::DiagnosticExportInProgress);
        }
        let id = Uuid::new_v4();
        let cancel = Arc::new(AtomicBool::new(false));
        tasks.insert(id, cancel.clone());
        Ok((id, cancel))
    }
    pub fn cancel(&self, id: Uuid) -> Result<(), AppError> {
        self.tasks
            .lock()
            .map_err(|_| AppError::StateUnavailable)?
            .get(&id)
            .ok_or(AppError::DiagnosticTaskNotFound)?
            .store(true, Ordering::Release);
        Ok(())
    }
    pub fn finish(&self, id: Uuid) {
        if let Ok(mut tasks) = self.tasks.lock() {
            tasks.remove(&id);
            self.changed.notify_all();
        }
    }

    pub(crate) fn cancel_all_and_wait(&self, timeout: Duration) -> Result<(), AppError> {
        let deadline = Instant::now() + timeout;
        let mut tasks = self.tasks.lock().map_err(|_| AppError::StateUnavailable)?;
        for cancel in tasks.values() {
            cancel.store(true, Ordering::Release);
        }

        while !tasks.is_empty() {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(AppError::UpdateDiagnosticCleanupTimeout);
            }
            let (next, wait) = self
                .changed
                .wait_timeout(tasks, remaining)
                .map_err(|_| AppError::StateUnavailable)?;
            tasks = next;
            if wait.timed_out() && !tasks.is_empty() {
                return Err(AppError::UpdateDiagnosticCleanupTimeout);
            }
        }
        Ok(())
    }
}

pub fn preview() -> DiagnosticPreviewDto {
    DiagnosticPreviewDto {
        included: vec![
            "environment.json",
            "runtime-status.json",
            "network/status.json",
            "network/route-traffic.json",
            "recovery-history.json",
            "client-log-tail.ndjson",
            "tun/status.json",
            "tun/component.json",
            "tun/recovery-summary.json",
            "manifest.json",
        ],
        excluded: vec![
            "profiles and subscription URLs",
            "active YAML and node credentials",
            "connection targets",
            "mihomo raw logs",
            "Controller secret and system proxy values",
            "TUN IPC HMAC, SID, network object values, and service logs",
            "ProgramData ledger, service.secret, and active.yaml",
        ],
        maximum_size_bytes: MAX_BUNDLE_BYTES,
    }
}

pub fn export_bundle(
    destination: &Path,
    status: DiagnosticStatusSnapshot,
    recovery: Vec<RecoveryRecordDto>,
    client_log: Vec<u8>,
    known_secret: &str,
    cancel: &AtomicBool,
) -> Result<(), AppError> {
    validate_destination(destination)?;
    let entries = build_entries(
        status.core,
        status.tun,
        status.routing,
        status.route_traffic,
        recovery,
        client_log,
    )?;
    let total = entries.iter().map(|(_, bytes)| bytes.len()).sum::<usize>();
    if total > MAX_BUNDLE_BYTES {
        return Err(AppError::DiagnosticSizeLimit);
    }
    for (_, bytes) in &entries {
        scan(bytes, known_secret)?;
    }
    if cancel.load(Ordering::Acquire) {
        return Err(AppError::DiagnosticCancelled);
    }

    let temporary = destination.with_extension(format!("zip.{}.part", Uuid::new_v4()));
    let result = (|| {
        let file = File::create(&temporary)?;
        let mut archive = ZipWriter::new(file);
        let options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .unix_permissions(0o600);
        for (name, bytes) in &entries {
            if cancel.load(Ordering::Acquire) {
                return Err(AppError::DiagnosticCancelled);
            }
            archive
                .start_file(name, options)
                .map_err(|_| AppError::DiagnosticDestinationInvalid)?;
            archive.write_all(bytes)?;
        }
        archive
            .finish()
            .map_err(|_| AppError::DiagnosticDestinationInvalid)?;
        rescan_archive(&temporary, known_secret)?;
        fs::rename(&temporary, destination)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

fn build_entries(
    status: CoreStatus,
    tun_status: TunStatusDto,
    routing_status: RoutingDiagnosticDto,
    route_traffic: Option<RouteTrafficDto>,
    recovery: Vec<RecoveryRecordDto>,
    mut client_log: Vec<u8>,
) -> Result<Vec<(String, Vec<u8>)>, AppError> {
    if client_log.len() > 256 * 1024 {
        client_log = client_log.split_off(client_log.len() - 256 * 1024);
    }
    let mut entries = vec![
        ("environment.json".to_string(), serde_json::to_vec_pretty(&serde_json::json!({ "app": "clashT", "version": env!("CARGO_PKG_VERSION"), "os": std::env::consts::OS, "arch": std::env::consts::ARCH, "generated_at": Utc::now() })).map_err(|_| AppError::DiagnosticDestinationInvalid)?),
        ("runtime-status.json".to_string(), serde_json::to_vec_pretty(&status).map_err(|_| AppError::DiagnosticDestinationInvalid)?),
        ("network/status.json".to_string(), serde_json::to_vec_pretty(&routing_status).map_err(|_| AppError::DiagnosticDestinationInvalid)?),
        ("network/route-traffic.json".to_string(), serde_json::to_vec_pretty(&route_traffic).map_err(|_| AppError::DiagnosticDestinationInvalid)?),
        ("recovery-history.json".to_string(), serde_json::to_vec_pretty(&recovery).map_err(|_| AppError::DiagnosticDestinationInvalid)?),
        ("client-log-tail.ndjson".to_string(), client_log),
        (
            "tun/status.json".to_string(),
            serde_json::to_vec_pretty(&serde_json::json!({
                "phase": tun_status.phase,
                "core_owner": tun_status.core_owner,
                "strict_route": tun_status.strict_route,
                "fallback_to_system_proxy": tun_status.fallback_to_system_proxy,
                "last_healthy_at": tun_status.last_healthy_at,
            }))
            .map_err(|_| AppError::DiagnosticDestinationInvalid)?,
        ),
        (
            "tun/component.json".to_string(),
            serde_json::to_vec_pretty(&serde_json::json!({
                "state": tun_status.component,
                "service_version": tun_status.service_version,
                "protocol_version": tun_status.protocol_version,
            }))
            .map_err(|_| AppError::DiagnosticDestinationInvalid)?,
        ),
        (
            "tun/recovery-summary.json".to_string(),
            serde_json::to_vec_pretty(&serde_json::json!({
                "phase": tun_status.phase,
                "attempt_count": tun_status.recovery_attempts,
                "generated_at": Utc::now(),
            }))
            .map_err(|_| AppError::DiagnosticDestinationInvalid)?,
        ),
    ];
    let manifest_entries = entries.iter().map(|(name, bytes)| serde_json::json!({ "path": name, "size": bytes.len(), "sha256": format!("{:x}", Sha256::digest(bytes)) })).collect::<Vec<_>>();
    entries.push((
        "manifest.json".to_string(),
        serde_json::to_vec_pretty(
            &serde_json::json!({ "schema_version": 1, "entries": manifest_entries }),
        )
        .map_err(|_| AppError::DiagnosticDestinationInvalid)?,
    ));
    Ok(entries)
}

fn validate_destination(path: &Path) -> Result<(), AppError> {
    if path.extension().and_then(|value| value.to_str()) != Some("zip")
        || path.file_name().is_none()
        || path.exists()
        || path.parent().is_none_or(|parent| !parent.is_dir())
    {
        return Err(AppError::DiagnosticDestinationInvalid);
    }
    Ok(())
}

fn scan(bytes: &[u8], known_secret: &str) -> Result<(), AppError> {
    let lower = String::from_utf8_lossy(bytes).to_ascii_lowercase();
    let forbidden = [
        "subscription-url",
        "subscription_url",
        "proxy-providers:",
        "\"proxy-providers\":",
        "proxies:",
        "\"proxies\":",
        "proxy-authorization",
        "username:",
        "\"username\":",
        "password:",
        "\"password\":",
        "uuid:",
        "\"uuid\":",
        "token=",
        "token:",
        "\"token\":",
        "secret:",
        "\"secret\":",
        "service.secret",
        "hmac",
        "s-1-5-",
        "\\program files\\",
        "/program files/",
        "\\users\\",
        "/users/",
        "programdata\\clasht",
        "active.yaml",
        "dns:",
        "\"dns\":",
        "interface:",
        "\"interface\":",
        "firewall",
        "http://",
        "https://",
    ];
    if (!known_secret.is_empty() && String::from_utf8_lossy(bytes).contains(known_secret))
        || forbidden.iter().any(|pattern| lower.contains(pattern))
        || contains_ipv4_address(&lower)
    {
        return Err(AppError::DiagnosticSensitiveContent);
    }
    Ok(())
}

fn contains_ipv4_address(value: &str) -> bool {
    value
        .split(|character: char| !character.is_ascii_digit() && character != '.')
        .filter(|candidate| candidate.matches('.').count() == 3)
        .any(|candidate| {
            candidate
                .split('.')
                .all(|octet| !octet.is_empty() && octet.parse::<u8>().is_ok())
        })
}

fn rescan_archive(path: &Path, known_secret: &str) -> Result<(), AppError> {
    let mut archive =
        ZipArchive::new(File::open(path)?).map_err(|_| AppError::DiagnosticDestinationInvalid)?;
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|_| AppError::DiagnosticDestinationInvalid)?;
        let name = entry.name().to_string();
        if !preview().included.contains(&name.as_str()) || entry.size() > MAX_BUNDLE_BYTES as u64 {
            return Err(AppError::DiagnosticSensitiveContent);
        }
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes)?;
        scan(&bytes, known_secret)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        commands::tun::{TunComponentAvailability, TunUiPhase},
        core::CoreOwner,
    };

    fn tun_status() -> TunStatusDto {
        TunStatusDto {
            component: TunComponentAvailability::Ready,
            phase: TunUiPhase::Disabled,
            service_version: Some(env!("CARGO_PKG_VERSION").to_string()),
            protocol_version: Some(1),
            strict_route: false,
            fallback_to_system_proxy: true,
            core_owner: CoreOwner::Local,
            last_healthy_at: None,
            recovery_attempts: 0,
            routing_assets_version: Some("2026-08-06.0728".into()),
            exclusion_revision: 3,
            exclusion_cidr_count: 2,
            direct_process_count: 1,
        }
    }

    fn routing_status() -> RoutingDiagnosticDto {
        RoutingDiagnosticDto {
            schema_version: 2,
            routing_policy: "smart",
            effective_core_mode: "rule",
            capture_mode: "system_proxy",
            dns_policy: "smart_split",
            dns_source: "clasht_managed",
            active_bundle_version: Some("2026-08-06.0728".into()),
            previous_bundle_version: None,
            last_update_attempt: None,
            last_update_error: None,
            last_rollback_succeeded: None,
            override_schema_version: 1,
            override_revision: 2,
            override_rule_count: 3,
            override_group_count: 1,
            override_validation_valid: true,
            override_validation_issue_count: 0,
            chain_enabled_count: 1,
            chain_dialer_kind: Some("select_group"),
            chain_exit_kind: Some("node"),
            speed_test_kind: Some("download"),
            speed_test_phase: Some("completed"),
            speed_test_elapsed_ms: Some(500),
            speed_test_transferred_bytes: Some(1_048_576),
            speed_test_error_code: None,
        }
    }

    #[test]
    fn rejects_sensitive_content() {
        let cases = [
            "password: private",
            "HMAC=abcdef",
            "S-1-5-21-1000-1001-1002-1003",
            r"C:\Program Files\clashT\service.exe",
            r"C:\Users\alice\profile.yaml",
            r"C:\ProgramData\clashT\state\network-ledger.json",
            "subscription_url: https://example.test/private",
            "service.secret",
            "active.yaml",
            "dns: [1.1.1.1]",
            "interface: Ethernet",
            "firewall rule body",
            "target=192.0.2.10",
        ];
        for case in cases {
            assert!(
                matches!(
                    scan(case.as_bytes(), ""),
                    Err(AppError::DiagnosticSensitiveContent)
                ),
                "sensitive case was accepted: {case}"
            );
        }
        assert!(matches!(
            scan(b"known-secret-value", "known-secret-value"),
            Err(AppError::DiagnosticSensitiveContent)
        ));
        assert!(scan(b"service_version=0.1.0 attempt_count=3", "").is_ok());
    }
    #[test]
    fn refuses_to_overwrite_destination() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bundle.zip");
        fs::write(&path, b"existing").unwrap();
        assert!(validate_destination(&path).is_err());
    }
    #[test]
    fn exports_only_the_fixed_allowlist() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bundle.zip");
        export_bundle(
            &path,
            DiagnosticStatusSnapshot {
                core: CoreStatus::default(),
                tun: tun_status(),
                routing: routing_status(),
                route_traffic: None,
            },
            Vec::new(),
            b"{\"event\":\"startup\"}\n".to_vec(),
            "known-secret",
            &AtomicBool::new(false),
        )
        .unwrap();
        let mut archive = ZipArchive::new(File::open(path).unwrap()).unwrap();
        let mut names = (0..archive.len())
            .map(|index| archive.by_index(index).unwrap().name().to_string())
            .collect::<Vec<_>>();
        names.sort();
        let mut expected = preview()
            .included
            .into_iter()
            .map(str::to_owned)
            .collect::<Vec<_>>();
        expected.sort();
        assert_eq!(names, expected);
    }

    #[test]
    fn tun_entries_contain_only_sanitized_schema_fields() {
        let entries = build_entries(
            CoreStatus::default(),
            tun_status(),
            routing_status(),
            None,
            Vec::new(),
            Vec::new(),
        )
        .unwrap();
        let expected = [
            (
                "network/status.json",
                [
                    "active_bundle_version",
                    "capture_mode",
                    "chain_dialer_kind",
                    "chain_enabled_count",
                    "chain_exit_kind",
                    "dns_policy",
                    "dns_source",
                    "effective_core_mode",
                    "last_rollback_succeeded",
                    "last_update_attempt",
                    "last_update_error",
                    "override_group_count",
                    "override_revision",
                    "override_rule_count",
                    "override_schema_version",
                    "override_validation_issue_count",
                    "override_validation_valid",
                    "previous_bundle_version",
                    "routing_policy",
                    "schema_version",
                    "speed_test_elapsed_ms",
                    "speed_test_error_code",
                    "speed_test_kind",
                    "speed_test_phase",
                    "speed_test_transferred_bytes",
                ]
                .as_slice(),
            ),
            (
                "tun/status.json",
                [
                    "core_owner",
                    "fallback_to_system_proxy",
                    "last_healthy_at",
                    "phase",
                    "strict_route",
                ]
                .as_slice(),
            ),
            (
                "tun/component.json",
                ["protocol_version", "service_version", "state"].as_slice(),
            ),
            (
                "tun/recovery-summary.json",
                ["attempt_count", "generated_at", "phase"].as_slice(),
            ),
        ];
        for (path, expected_keys) in expected {
            let bytes = &entries.iter().find(|(name, _)| name == path).unwrap().1;
            let value: serde_json::Value = serde_json::from_slice(bytes).unwrap();
            let mut keys = value
                .as_object()
                .unwrap()
                .keys()
                .map(String::as_str)
                .collect::<Vec<_>>();
            keys.sort_unstable();
            assert_eq!(keys, expected_keys);
            scan(bytes, "known-secret").unwrap();
        }
    }
    #[test]
    fn cancellation_does_not_leave_a_destination_or_partial_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cancelled.zip");
        let error = export_bundle(
            &path,
            DiagnosticStatusSnapshot {
                core: CoreStatus::default(),
                tun: tun_status(),
                routing: routing_status(),
                route_traffic: None,
            },
            Vec::new(),
            Vec::new(),
            "secret",
            &AtomicBool::new(true),
        )
        .unwrap_err();
        assert!(matches!(error, AppError::DiagnosticCancelled));
        assert!(!path.exists());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}
