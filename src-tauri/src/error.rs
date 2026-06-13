use serde::Serialize;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AppError {
    #[error("core state lock is unavailable")]
    StateUnavailable,
    #[error("invalid core transition: {from} -> {to}")]
    InvalidTransition { from: String, to: String },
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
        };

        Self {
            code,
            message: error.to_string(),
        }
    }
}
