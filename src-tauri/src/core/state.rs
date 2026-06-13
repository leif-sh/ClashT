use serde::{Deserialize, Serialize};

use crate::error::AppError;

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CorePhase {
    #[default]
    Stopped,
    Starting,
    Running,
    Stopping,
    Error,
}

impl std::fmt::Display for CorePhase {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let value = match self {
            Self::Stopped => "stopped",
            Self::Starting => "starting",
            Self::Running => "running",
            Self::Stopping => "stopping",
            Self::Error => "error",
        };
        formatter.write_str(value)
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
pub struct CoreStatus {
    pub phase: CorePhase,
    pub last_error: Option<String>,
    pub restart_attempts: u8,
}

#[derive(Debug, Default)]
pub struct CoreManager {
    status: CoreStatus,
}

impl CoreManager {
    pub fn status(&self) -> CoreStatus {
        self.status.clone()
    }

    pub fn transition(&mut self, target: CorePhase) -> Result<CoreStatus, AppError> {
        if !self.status.phase.can_transition_to(target) {
            return Err(AppError::InvalidTransition {
                from: self.status.phase.to_string(),
                to: target.to_string(),
            });
        }

        self.status.phase = target;
        self.status.last_error =
            (target == CorePhase::Error).then(|| "simulated core failure".to_string());

        Ok(self.status())
    }
}

impl CorePhase {
    fn can_transition_to(self, target: Self) -> bool {
        matches!(
            (self, target),
            (Self::Stopped, Self::Starting | Self::Error)
                | (Self::Starting, Self::Running | Self::Stopped | Self::Error)
                | (Self::Running, Self::Stopping | Self::Error)
                | (Self::Stopping, Self::Stopped | Self::Error)
                | (Self::Error, Self::Stopped | Self::Starting)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{CoreManager, CorePhase};

    #[test]
    fn follows_the_normal_lifecycle() {
        let mut manager = CoreManager::default();

        assert_eq!(
            manager.transition(CorePhase::Starting).unwrap().phase,
            CorePhase::Starting
        );
        assert_eq!(
            manager.transition(CorePhase::Running).unwrap().phase,
            CorePhase::Running
        );
        assert_eq!(
            manager.transition(CorePhase::Stopping).unwrap().phase,
            CorePhase::Stopping
        );
        assert_eq!(
            manager.transition(CorePhase::Stopped).unwrap().phase,
            CorePhase::Stopped
        );
    }

    #[test]
    fn rejects_invalid_transitions_without_changing_state() {
        let mut manager = CoreManager::default();

        let error = manager.transition(CorePhase::Running).unwrap_err();

        assert_eq!(
            error.to_string(),
            "invalid core transition: stopped -> running"
        );
        assert_eq!(manager.status().phase, CorePhase::Stopped);
    }

    #[test]
    fn records_and_clears_simulated_errors() {
        let mut manager = CoreManager::default();

        let failed = manager.transition(CorePhase::Error).unwrap();
        assert_eq!(failed.last_error.as_deref(), Some("simulated core failure"));

        let recovered = manager.transition(CorePhase::Stopped).unwrap();
        assert_eq!(recovered.last_error, None);
    }
}
