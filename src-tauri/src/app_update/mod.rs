mod guard;

pub(crate) use guard::{PreparedUpdateInstall, UpdateInstallGuard};

use tauri::{AppHandle, Manager};

use crate::error::AppError;

pub(crate) fn ensure_mutations_allowed(app: &AppHandle) -> Result<(), AppError> {
    app.state::<UpdateInstallGuard>().ensure_mutations_allowed()
}
