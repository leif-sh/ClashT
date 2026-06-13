use serde::Serialize;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AppError {
    #[error("core state lock is unavailable")]
    StateUnavailable,
    #[error("invalid core transition: {from} -> {to}")]
    InvalidTransition { from: String, to: String },
    #[error("core is already stopped")]
    CoreAlreadyStopped,
    #[error("failed to launch mihomo core")]
    CoreLaunchFailed,
    #[error("mihomo controller did not become healthy")]
    CoreHealthFailed,
    #[error("failed to stop mihomo core")]
    CoreStopFailed,
    #[error("a valid profile is required")]
    ProfileRequired,
    #[error("the active runtime configuration is invalid")]
    InvalidRuntimeConfig,
    #[error("mihomo rejected the candidate configuration")]
    #[allow(dead_code)]
    CoreConfigTestFailed,
    #[error("mihomo could not reload the active configuration")]
    #[allow(dead_code)]
    CoreReloadFailed,
    #[error("application path is unavailable: {0}")]
    PathUnavailable(String),
    #[error("failed to access application file")]
    FileAccess(#[source] std::io::Error),
    #[error("application settings are invalid")]
    InvalidSettings,
    #[error("failed to generate controller secret")]
    SecretGeneration,
    #[error("desktop integration failed")]
    DesktopIntegration,
    #[error("failed to restrict sensitive file permissions")]
    SensitiveFilePermissions,
}

#[derive(Debug, Serialize)]
pub struct CommandError {
    pub code: &'static str,
    pub message: String,
}

impl From<AppError> for CommandError {
    fn from(error: AppError) -> Self {
        let code = match error {
            AppError::StateUnavailable => "state_unavailable",
            AppError::InvalidTransition { .. } => "invalid_transition",
            AppError::CoreAlreadyStopped => "core_already_stopped",
            AppError::CoreLaunchFailed => "core_launch_failed",
            AppError::CoreHealthFailed => "core_health_failed",
            AppError::CoreStopFailed => "core_stop_failed",
            AppError::ProfileRequired => "profile_required",
            AppError::InvalidRuntimeConfig => "invalid_runtime_config",
            AppError::CoreConfigTestFailed => "core_config_test_failed",
            AppError::CoreReloadFailed => "core_reload_failed",
            AppError::PathUnavailable(_) => "path_unavailable",
            AppError::FileAccess(_) => "file_access",
            AppError::InvalidSettings => "invalid_settings",
            AppError::SecretGeneration => "secret_generation",
            AppError::DesktopIntegration => "desktop_integration",
            AppError::SensitiveFilePermissions => "sensitive_file_permissions",
        };

        let message = match &error {
            AppError::CoreLaunchFailed => "mihomo core could not be launched".to_string(),
            AppError::CoreHealthFailed => "mihomo controller did not become healthy".to_string(),
            AppError::CoreStopFailed => "mihomo core could not be stopped".to_string(),
            AppError::ProfileRequired => {
                "add or import a valid profile before starting mihomo".to_string()
            }
            AppError::InvalidRuntimeConfig => "the active profile is not safe to run".to_string(),
            AppError::CoreConfigTestFailed => "mihomo rejected the candidate profile".to_string(),
            AppError::CoreReloadFailed => "mihomo could not reload the active profile".to_string(),
            AppError::PathUnavailable(_) => "application directory is unavailable".to_string(),
            AppError::FileAccess(_) => "application storage is unavailable".to_string(),
            AppError::SecretGeneration => "controller secret could not be prepared".to_string(),
            AppError::DesktopIntegration => "desktop integration is unavailable".to_string(),
            AppError::SensitiveFilePermissions => {
                "sensitive application storage is not private".to_string()
            }
            _ => error.to_string(),
        };

        Self { code, message }
    }
}

impl From<std::io::Error> for AppError {
    fn from(error: std::io::Error) -> Self {
        Self::FileAccess(error)
    }
}

#[cfg(test)]
mod tests {
    use super::{AppError, CommandError};

    #[test]
    fn exposes_stable_error_codes() {
        let error = CommandError::from(AppError::CoreAlreadyStopped);

        assert_eq!(error.code, "core_already_stopped");
        assert_eq!(error.message, "core is already stopped");
    }

    #[test]
    fn exposes_profile_required_without_a_private_path() {
        let error = CommandError::from(AppError::ProfileRequired);

        assert_eq!(error.code, "profile_required");
        assert_eq!(
            error.message,
            "add or import a valid profile before starting mihomo"
        );
    }
}
