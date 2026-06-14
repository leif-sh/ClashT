use std::path::Path;

use tauri::AppHandle;

use crate::{core::MihomoAdapter, error::AppError};

pub(crate) struct ConfigValidator;

impl ConfigValidator {
    pub(crate) fn validate(
        app: &AppHandle,
        runtime_dir: &Path,
        candidate_path: &Path,
    ) -> Result<(), AppError> {
        MihomoAdapter::test_config(app, runtime_dir, candidate_path)
    }
}
