use std::path::Path;

use tauri::AppHandle;

use crate::{core::MihomoAdapter, error::AppError};

pub(crate) struct ConfigValidator;

impl ConfigValidator {
    pub(crate) fn validate<F>(
        app: &AppHandle,
        runtime_dir: &Path,
        candidate_path: &Path,
        on_retry: F,
    ) -> Result<(), AppError>
    where
        F: FnOnce(),
    {
        MihomoAdapter::test_config_with_retry(app, runtime_dir, candidate_path, on_retry)
    }
}
