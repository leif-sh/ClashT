use std::{collections::VecDeque, fs, path::PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::AppError;

const MAX_RECORDS: usize = 50;

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct RecoveryRecordDto {
    pub id: Uuid,
    pub occurred_at: DateTime<Utc>,
    pub exit_code: Option<i32>,
    pub attempts: u8,
    pub outcome: RecoveryOutcome,
    pub error_code: Option<String>,
    pub completed_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RecoveryOutcome {
    Pending,
    Recovered,
    Stopped,
    Exhausted,
    Blocked,
}

#[derive(Deserialize, Serialize)]
struct Store {
    version: u8,
    records: VecDeque<RecoveryRecordDto>,
}

pub struct RecoveryHistoryRepository {
    path: PathBuf,
    records: VecDeque<RecoveryRecordDto>,
}

impl RecoveryHistoryRepository {
    pub fn load(path: PathBuf) -> Result<Self, AppError> {
        if !path.exists() {
            return Ok(Self {
                path,
                records: VecDeque::new(),
            });
        }
        let store: Store = match serde_json::from_slice::<Store>(&fs::read(&path)?) {
            Ok(store) if store.version == 1 => store,
            _ => {
                let backup =
                    path.with_extension(format!("json.corrupt-{}", Utc::now().timestamp()));
                let _ = fs::rename(&path, backup);
                return Ok(Self {
                    path,
                    records: VecDeque::new(),
                });
            }
        };
        Ok(Self {
            path,
            records: store.records,
        })
    }

    pub fn list(&self) -> Vec<RecoveryRecordDto> {
        self.records.iter().cloned().collect()
    }

    pub fn record_crash(&mut self, exit_code: Option<i32>) -> Result<Uuid, AppError> {
        let id = Uuid::new_v4();
        self.records.push_front(RecoveryRecordDto {
            id,
            occurred_at: Utc::now(),
            exit_code,
            attempts: 0,
            outcome: RecoveryOutcome::Pending,
            error_code: Some("core_unexpected_exit".to_string()),
            completed_at: None,
        });
        self.records.truncate(MAX_RECORDS);
        self.save()?;
        Ok(id)
    }

    pub fn update(
        &mut self,
        id: Uuid,
        attempts: u8,
        outcome: RecoveryOutcome,
    ) -> Result<(), AppError> {
        if let Some(record) = self.records.iter_mut().find(|record| record.id == id) {
            record.attempts = attempts;
            record.outcome = outcome;
            if !matches!(outcome, RecoveryOutcome::Pending) {
                record.completed_at = Some(Utc::now());
            }
            self.save()?;
        }
        Ok(())
    }

    fn save(&self) -> Result<(), AppError> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let temporary = self.path.with_extension("json.tmp");
        fs::write(
            &temporary,
            serde_json::to_vec_pretty(&Store {
                version: 1,
                records: self.records.clone(),
            })
            .map_err(|_| AppError::RecoveryHistoryCorrupt)?,
        )?;
        fs::rename(temporary, &self.path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn persists_bounded_recovery_history() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("recovery.json");
        let mut repository = RecoveryHistoryRepository::load(path.clone()).unwrap();
        for code in 0..55 {
            repository.record_crash(Some(code)).unwrap();
        }
        assert_eq!(
            RecoveryHistoryRepository::load(path).unwrap().list().len(),
            50
        );
    }

    #[test]
    fn corrupt_history_is_backed_up_and_recovers_empty() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("recovery.json");
        fs::write(&path, b"not-json").unwrap();
        let repository = RecoveryHistoryRepository::load(path.clone()).unwrap();
        assert!(repository.list().is_empty());
        assert!(!path.exists());
        assert!(fs::read_dir(dir.path()).unwrap().any(|entry| entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .contains("corrupt")));
    }
}
