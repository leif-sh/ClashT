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

use chrono::Utc;
use serde::Serialize;
use sha2::{Digest, Sha256};
use uuid::Uuid;
use zip::{write::SimpleFileOptions, CompressionMethod, ZipArchive, ZipWriter};

use crate::{core::CoreStatus, error::AppError, recovery::RecoveryRecordDto};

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
            "recovery-history.json",
            "client-log-tail.ndjson",
            "manifest.json",
        ],
        excluded: vec![
            "profiles and subscription URLs",
            "active YAML and node credentials",
            "connection targets",
            "mihomo raw logs",
            "Controller secret and system proxy values",
        ],
        maximum_size_bytes: MAX_BUNDLE_BYTES,
    }
}

pub fn export_bundle(
    destination: &Path,
    status: CoreStatus,
    recovery: Vec<RecoveryRecordDto>,
    client_log: Vec<u8>,
    known_secret: &str,
    cancel: &AtomicBool,
) -> Result<(), AppError> {
    validate_destination(destination)?;
    let entries = build_entries(status, recovery, client_log)?;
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
    recovery: Vec<RecoveryRecordDto>,
    mut client_log: Vec<u8>,
) -> Result<Vec<(String, Vec<u8>)>, AppError> {
    if client_log.len() > 256 * 1024 {
        client_log = client_log.split_off(client_log.len() - 256 * 1024);
    }
    let mut entries = vec![
        ("environment.json".to_string(), serde_json::to_vec_pretty(&serde_json::json!({ "app": "clashT", "version": env!("CARGO_PKG_VERSION"), "os": std::env::consts::OS, "arch": std::env::consts::ARCH, "generated_at": Utc::now() })).map_err(|_| AppError::DiagnosticDestinationInvalid)?),
        ("runtime-status.json".to_string(), serde_json::to_vec_pretty(&status).map_err(|_| AppError::DiagnosticDestinationInvalid)?),
        ("recovery-history.json".to_string(), serde_json::to_vec_pretty(&recovery).map_err(|_| AppError::DiagnosticDestinationInvalid)?),
        ("client-log-tail.ndjson".to_string(), client_log),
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
        "proxy-authorization",
        "password:",
        "uuid:",
        "token=",
        "secret:",
    ];
    if (!known_secret.is_empty() && String::from_utf8_lossy(bytes).contains(known_secret))
        || forbidden.iter().any(|pattern| lower.contains(pattern))
    {
        return Err(AppError::DiagnosticSensitiveContent);
    }
    Ok(())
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
    #[test]
    fn rejects_sensitive_content() {
        assert!(matches!(
            scan(b"password: private", ""),
            Err(AppError::DiagnosticSensitiveContent)
        ));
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
            CoreStatus::default(),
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
    fn cancellation_does_not_leave_a_destination_or_partial_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cancelled.zip");
        let error = export_bundle(
            &path,
            CoreStatus::default(),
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
