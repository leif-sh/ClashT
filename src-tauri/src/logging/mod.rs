use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::PathBuf,
    sync::Mutex,
};

use chrono::Utc;
use serde::Serialize;

const MAX_LOG_SIZE: u64 = 5 * 1024 * 1024;
const MAX_BACKUPS: usize = 3;

#[derive(Serialize)]
struct SafeLogRecord<'a> {
    timestamp: String,
    level: &'a str,
    component: &'static str,
    event: &'a str,
    outcome: &'a str,
    attempt: Option<u8>,
    code: Option<i32>,
}

pub struct StructuredLogService {
    path: PathBuf,
    writer: Mutex<()>,
}

impl StructuredLogService {
    pub fn new(path: PathBuf) -> Self {
        for index in (MAX_BACKUPS + 1)..=(MAX_BACKUPS + 3) {
            let stale = path.with_extension(format!("log.{index}"));
            if stale.exists() {
                let _ = fs::remove_file(stale);
            }
        }
        Self {
            path,
            writer: Mutex::new(()),
        }
    }

    pub fn write(
        &self,
        level: &'static str,
        event: &'static str,
        outcome: &'static str,
        attempt: Option<u8>,
        code: Option<i32>,
    ) {
        let Ok(_guard) = self.writer.lock() else {
            return;
        };
        let record = SafeLogRecord {
            timestamp: Utc::now().to_rfc3339(),
            level,
            component: "core",
            event,
            outcome,
            attempt,
            code,
        };
        let _ = self.write_record(&record);
    }

    fn write_record(&self, record: &SafeLogRecord<'_>) -> std::io::Result<()> {
        if fs::metadata(&self.path).is_ok_and(|metadata| metadata.len() >= MAX_LOG_SIZE) {
            self.rotate()?;
        }
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        serde_json::to_writer(&mut file, record)?;
        writeln!(file)
    }

    fn rotate(&self) -> std::io::Result<()> {
        let oldest = self.path.with_extension(format!("log.{MAX_BACKUPS}"));
        if oldest.exists() {
            fs::remove_file(oldest)?;
        }
        for index in (1..MAX_BACKUPS).rev() {
            let from = self.path.with_extension(format!("log.{index}"));
            let to = self.path.with_extension(format!("log.{}", index + 1));
            if from.exists() {
                fs::rename(from, to)?;
            }
        }
        if self.path.exists() {
            fs::rename(&self.path, self.path.with_extension("log.1"))?;
        }
        Ok(())
    }

    pub fn tail(&self, max_bytes: usize) -> Vec<u8> {
        let Ok(bytes) = fs::read(&self.path) else {
            return Vec::new();
        };
        let mut start = bytes.len().saturating_sub(max_bytes);
        if start > 0 {
            start += bytes[start..]
                .iter()
                .position(|byte| *byte == b'\n')
                .map_or(bytes.len() - start, |position| position + 1);
        }
        bytes[start..].to_vec()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_serializes_fixed_safe_fields() {
        let dir = tempfile::tempdir().unwrap();
        let service = StructuredLogService::new(dir.path().join("client.log"));
        service.write("info", "core_recovery", "succeeded", Some(1), None);
        let value: serde_json::Value = serde_json::from_slice(&service.tail(4096)).unwrap();
        assert_eq!(value["event"], "core_recovery");
        assert!(value.get("message").is_none());
    }

    #[test]
    fn repeated_rotation_keeps_only_three_backups() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("client.log");
        let service = StructuredLogService::new(path.clone());
        for _ in 0..6 {
            fs::write(&path, vec![b'x'; MAX_LOG_SIZE as usize]).unwrap();
            service.write("info", "rotation_test", "ok", None, None);
        }
        assert!(path.with_extension("log.1").exists());
        assert!(path.with_extension("log.2").exists());
        assert!(path.with_extension("log.3").exists());
        assert!(!path.with_extension("log.4").exists());
    }
}
