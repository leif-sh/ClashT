use std::path::Path;

use clasht_tun_protocol::{
    decode_frame, encode_frame, sign_request, verify_response, AuthenticatedResponse,
    ServiceStatus, StopReason, TunRequest, TunResponse, PROTOCOL_VERSION,
};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::error::AppError;

pub(crate) trait TunServiceControl: Send {
    #[allow(dead_code)] // Owner claiming uses this handshake when the Task 5 orchestrator is wired.
    fn get_status(&mut self) -> Result<ServiceStatus, AppError>;
    fn start(&mut self, config_path: &Path) -> Result<ServiceStatus, AppError>;
    fn reload(&mut self, config_path: &Path) -> Result<ServiceStatus, AppError>;
    fn stop(&mut self, reason: StopReason) -> Result<ServiceStatus, AppError>;
}

trait TunTransport: Send {
    fn exchange(&mut self, request: &[u8]) -> Result<Vec<u8>, AppError>;
}

pub(crate) struct TunServiceClient {
    secret: [u8; 32],
    transport: Box<dyn TunTransport>,
}

impl TunServiceClient {
    // The installer-owned secret and timeout-safe Windows pipe transport are wired by the
    // transition task. Until then, local mode receives an explicitly unavailable client.
    pub(crate) fn unavailable() -> Self {
        Self {
            secret: [0; 32],
            transport: Box::new(UnavailableTransport),
        }
    }

    #[cfg(test)]
    fn with_transport(secret: [u8; 32], transport: impl TunTransport + 'static) -> Self {
        Self {
            secret,
            transport: Box::new(transport),
        }
    }

    fn request(&mut self, body: TunRequest) -> Result<TunResponse, AppError> {
        let request_id = Uuid::new_v4();
        let mut nonce = [0_u8; 16];
        getrandom::fill(&mut nonce).map_err(|_| AppError::TunServiceUnavailable)?;
        let request = sign_request(&self.secret, request_id, nonce, body)
            .map_err(|_| AppError::TunServiceProtocolInvalid)?;
        let payload =
            serde_json::to_vec(&request).map_err(|_| AppError::TunServiceProtocolInvalid)?;
        let frame = encode_frame(&payload).map_err(|_| AppError::TunServiceProtocolInvalid)?;
        let response = self.transport.exchange(&frame)?;
        let payload = decode_frame(&response).map_err(|_| AppError::TunServiceProtocolInvalid)?;
        let response: AuthenticatedResponse =
            serde_json::from_slice(payload).map_err(|_| AppError::TunServiceProtocolInvalid)?;
        verify_response(&self.secret, &response)
            .map_err(|_| AppError::TunServiceProtocolInvalid)?;
        if response.request_id != request_id {
            return Err(AppError::TunServiceProtocolInvalid);
        }
        Ok(response.body)
    }

    fn operation_status(&mut self, body: TunRequest) -> Result<ServiceStatus, AppError> {
        match self.request(body)? {
            TunResponse::Completed(status) if status.protocol_version == PROTOCOL_VERSION => {
                Ok(status)
            }
            TunResponse::Rejected { code } => Err(map_service_error(code)),
            TunResponse::Accepted { .. } => Err(AppError::TunServiceRejected),
            TunResponse::Status(_) | TunResponse::Completed(_) => {
                Err(AppError::TunServiceProtocolInvalid)
            }
        }
    }

    fn config_request(
        &mut self,
        config_path: &Path,
        reload: bool,
    ) -> Result<ServiceStatus, AppError> {
        let config = std::fs::read(config_path)?;
        let config_sha256 = Sha256::digest(&config).into();
        let body = if reload {
            TunRequest::ReloadTun {
                config,
                config_sha256,
            }
        } else {
            TunRequest::StartTun {
                config,
                config_sha256,
            }
        };
        self.operation_status(body)
    }
}

impl TunServiceControl for TunServiceClient {
    fn get_status(&mut self) -> Result<ServiceStatus, AppError> {
        match self.request(TunRequest::GetStatus)? {
            TunResponse::Status(status) if status.protocol_version == PROTOCOL_VERSION => {
                Ok(status)
            }
            TunResponse::Rejected { code } => Err(map_service_error(code)),
            _ => Err(AppError::TunServiceProtocolInvalid),
        }
    }

    fn start(&mut self, config_path: &Path) -> Result<ServiceStatus, AppError> {
        self.config_request(config_path, false)
    }

    fn reload(&mut self, config_path: &Path) -> Result<ServiceStatus, AppError> {
        self.config_request(config_path, true)
    }

    fn stop(&mut self, reason: StopReason) -> Result<ServiceStatus, AppError> {
        self.operation_status(TunRequest::StopTun { reason })
    }
}

fn map_service_error(code: clasht_tun_protocol::ServiceErrorCode) -> AppError {
    use clasht_tun_protocol::ServiceErrorCode;

    match code {
        ServiceErrorCode::AuthenticationFailed | ServiceErrorCode::ProtocolMismatch => {
            AppError::TunServiceProtocolInvalid
        }
        ServiceErrorCode::InvalidConfig => AppError::CoreConfigTestFailed,
        ServiceErrorCode::CoreStartFailed => AppError::CoreLaunchFailed,
        ServiceErrorCode::CoreStopFailed => AppError::CoreStopFailed,
        ServiceErrorCode::NetworkCleanupFailed | ServiceErrorCode::RecoveryRequired => {
            AppError::TunRecoveryRequired
        }
    }
}

struct UnavailableTransport;

impl TunTransport for UnavailableTransport {
    fn exchange(&mut self, _request: &[u8]) -> Result<Vec<u8>, AppError> {
        Err(AppError::TunServiceUnavailable)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use clasht_tun_protocol::{
        decode_frame, encode_frame, sign_response, verify_request, AuthenticatedRequest,
        ServicePhase, ServiceStatus, TunResponse, PROTOCOL_VERSION,
    };

    use super::*;

    const SECRET: [u8; 32] = [0x45; 32];

    struct ReplyTransport {
        replies: VecDeque<TunResponse>,
    }

    impl TunTransport for ReplyTransport {
        fn exchange(&mut self, request: &[u8]) -> Result<Vec<u8>, AppError> {
            let request: AuthenticatedRequest = serde_json::from_slice(
                decode_frame(request).map_err(|_| AppError::TunServiceProtocolInvalid)?,
            )
            .map_err(|_| AppError::TunServiceProtocolInvalid)?;
            verify_request(&SECRET, &request).map_err(|_| AppError::TunServiceProtocolInvalid)?;
            let response = sign_response(
                &SECRET,
                request.request_id,
                [0x99; 16],
                self.replies.pop_front().unwrap(),
            )
            .unwrap();
            encode_frame(&serde_json::to_vec(&response).unwrap())
                .map_err(|_| AppError::TunServiceProtocolInvalid)
        }
    }

    fn status(phase: ServicePhase) -> ServiceStatus {
        ServiceStatus {
            protocol_version: PROTOCOL_VERSION,
            service_version: "0.1.0-1".into(),
            core_version: "1.19.27".into(),
            phase,
            active_lease: None,
            recovery_attempts: 0,
        }
    }

    #[test]
    fn authenticates_and_correlates_service_responses() {
        let mut client = TunServiceClient::with_transport(
            SECRET,
            ReplyTransport {
                replies: VecDeque::from([TunResponse::Status(status(ServicePhase::Running))]),
            },
        );

        assert_eq!(client.get_status().unwrap().phase, ServicePhase::Running);
    }

    #[test]
    fn unavailable_transport_is_reported_without_falling_back_to_local_core() {
        let mut client = TunServiceClient::unavailable();
        assert!(matches!(
            client.get_status(),
            Err(AppError::TunServiceUnavailable)
        ));
    }

    #[test]
    fn stable_service_rejections_preserve_recovery_semantics() {
        let mut client = TunServiceClient::with_transport(
            SECRET,
            ReplyTransport {
                replies: VecDeque::from([TunResponse::Rejected {
                    code: clasht_tun_protocol::ServiceErrorCode::NetworkCleanupFailed,
                }]),
            },
        );
        assert!(matches!(
            client.get_status(),
            Err(AppError::TunRecoveryRequired)
        ));
    }
}
