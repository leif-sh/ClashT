use std::time::Instant;

use base64::{engine::general_purpose::STANDARD, Engine};
use clasht_tun_protocol::{
    decode_frame, encode_frame, sign_response, verify_request, AuthenticatedRequest, NonceWindow,
    ProtocolError, ServiceErrorCode, StopReason, TunRequest, TunResponse,
};

use crate::core::{harden_tun_config, CoreConfigError, ValidatedConfig};
use thiserror::Error;

#[derive(Debug, Eq, Error, PartialEq)]
pub enum IpcError {
    #[error(transparent)]
    Protocol(#[from] ProtocolError),
    #[error("IPC payload is not a valid authenticated request")]
    MalformedRequest,
    #[error("IPC response could not be serialized")]
    MalformedResponse,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ValidatedTunRequest {
    GetStatus,
    StartTun(ValidatedConfig),
    ReloadTun(ValidatedConfig),
    StopTun {
        reason: StopReason,
    },
    RepairNetworkState,
    InstallRoutingBundle {
        bundle: Vec<u8>,
        bundle_sha256: [u8; 32],
        version: String,
        manifest_signature: String,
        allow_downgrade: bool,
    },
    PrepareServiceUpgrade,
}

pub trait TunRequestHandler {
    fn handle(&mut self, request: ValidatedTunRequest) -> TunResponse;
}

pub fn validate_request_config(
    request: &TunRequest,
) -> Result<Option<ValidatedConfig>, CoreConfigError> {
    match request {
        TunRequest::StartTun {
            config,
            config_sha256,
        }
        | TunRequest::ReloadTun {
            config,
            config_sha256,
        } => harden_tun_config(config, *config_sha256).map(Some),
        _ => Ok(None),
    }
}

// 必须先完成协议版本和 HMAC 校验，再占用 nonce；否则攻击者可用伪造请求耗尽窗口并阻断合法客户端。
pub fn parse_authenticated_request(
    secret: &[u8],
    nonces: &mut NonceWindow,
    frame: &[u8],
    now: Instant,
) -> Result<AuthenticatedRequest, IpcError> {
    let payload = decode_frame(frame)?;
    let request: AuthenticatedRequest =
        serde_json::from_slice(payload).map_err(|_| IpcError::MalformedRequest)?;
    verify_request(secret, &request)?;
    nonces.check_and_record(request.nonce, now)?;
    Ok(request)
}

pub fn dispatch_authenticated_frame(
    secret: &[u8],
    nonces: &mut NonceWindow,
    frame: &[u8],
    now: Instant,
    handler: &mut impl TunRequestHandler,
) -> Result<Vec<u8>, IpcError> {
    let request = parse_authenticated_request(secret, nonces, frame, now)?;
    let response = match validated_request(request.body) {
        Ok(request) => handler.handle(request),
        Err(code) => TunResponse::Rejected { code },
    };
    let mut response_nonce = [0_u8; 16];
    getrandom::fill(&mut response_nonce).map_err(|_| IpcError::MalformedResponse)?;
    let response = sign_response(secret, request.request_id, response_nonce, response)?;
    let payload = serde_json::to_vec(&response).map_err(|_| IpcError::MalformedResponse)?;
    encode_frame(&payload).map_err(Into::into)
}

fn validated_request(request: TunRequest) -> Result<ValidatedTunRequest, ServiceErrorCode> {
    match request {
        TunRequest::GetStatus => Ok(ValidatedTunRequest::GetStatus),
        TunRequest::StartTun {
            config,
            config_sha256,
        } => harden_tun_config(&config, config_sha256)
            .map(ValidatedTunRequest::StartTun)
            .map_err(|_| ServiceErrorCode::InvalidConfig),
        TunRequest::ReloadTun {
            config,
            config_sha256,
        } => harden_tun_config(&config, config_sha256)
            .map(ValidatedTunRequest::ReloadTun)
            .map_err(|_| ServiceErrorCode::InvalidConfig),
        TunRequest::StopTun { reason } => Ok(ValidatedTunRequest::StopTun { reason }),
        TunRequest::RepairNetworkState => Ok(ValidatedTunRequest::RepairNetworkState),
        TunRequest::InstallRoutingBundle {
            bundle_base64,
            bundle_sha256,
            version,
            manifest_signature,
            allow_downgrade,
        } => {
            if bundle_base64.len() > clasht_tun_protocol::MAX_ROUTING_BUNDLE_BYTES * 2
                || version.is_empty()
                || version.len() > 32
                || manifest_signature.is_empty()
                || manifest_signature.len() > 4 * 1024
            {
                return Err(ServiceErrorCode::RoutingAssetsInvalid);
            }
            let bundle = STANDARD
                .decode(bundle_base64)
                .map_err(|_| ServiceErrorCode::RoutingAssetsInvalid)?;
            if bundle.is_empty() || bundle.len() > clasht_tun_protocol::MAX_ROUTING_BUNDLE_BYTES {
                return Err(ServiceErrorCode::RoutingAssetsInvalid);
            }
            Ok(ValidatedTunRequest::InstallRoutingBundle {
                bundle,
                bundle_sha256,
                version,
                manifest_signature,
                allow_downgrade,
            })
        }
        TunRequest::PrepareServiceUpgrade => Ok(ValidatedTunRequest::PrepareServiceUpgrade),
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use clasht_tun_protocol::{
        decode_frame, encode_frame, sign_request, verify_response, AuthenticatedResponse,
        NonceWindow, ProtocolError, ServiceErrorCode, ServicePhase, ServiceStatus, TunRequest,
        TunResponse, PROTOCOL_VERSION,
    };
    use sha2::{Digest, Sha256};
    use uuid::Uuid;

    use super::{
        dispatch_authenticated_frame, parse_authenticated_request, validate_request_config,
        IpcError, TunRequestHandler, ValidatedTunRequest,
    };

    const SECRET: [u8; 32] = [0x33; 32];

    #[derive(Default)]
    struct FakeHandler {
        calls: Vec<ValidatedTunRequest>,
    }

    impl TunRequestHandler for FakeHandler {
        fn handle(&mut self, request: ValidatedTunRequest) -> TunResponse {
            self.calls.push(request);
            TunResponse::Status(ServiceStatus {
                protocol_version: PROTOCOL_VERSION,
                service_version: "0.1.0-1".into(),
                core_version: "1.19.27".into(),
                routing_assets_version: crate::installer::ROUTING_ASSETS_VERSION.into(),
                phase: ServicePhase::Stopped,
                active_lease: None,
                recovery_attempts: 0,
            })
        }
    }

    fn frame(body: TunRequest, nonce: [u8; 16]) -> Vec<u8> {
        let request = sign_request(&SECRET, Uuid::new_v4(), nonce, body).unwrap();
        encode_frame(&serde_json::to_vec(&request).unwrap()).unwrap()
    }

    fn response(frame: &[u8]) -> AuthenticatedResponse {
        serde_json::from_slice(decode_frame(frame).unwrap()).unwrap()
    }

    #[test]
    fn authenticated_frame_is_verified_before_nonce_is_committed() {
        let now = Instant::now();
        let mut nonces = NonceWindow::new(Duration::from_secs(60), 256);
        let mut request =
            sign_request(&SECRET, Uuid::new_v4(), [7; 16], TunRequest::GetStatus).unwrap();
        request.mac[0] ^= 0xff;
        let invalid = encode_frame(&serde_json::to_vec(&request).unwrap()).unwrap();

        assert_eq!(
            parse_authenticated_request(&SECRET, &mut nonces, &invalid, now),
            Err(IpcError::Protocol(ProtocolError::AuthenticationFailed))
        );
        assert_eq!(nonces.len(), 0);

        let valid = sign_request(&SECRET, Uuid::new_v4(), [7; 16], TunRequest::GetStatus).unwrap();
        let valid = encode_frame(&serde_json::to_vec(&valid).unwrap()).unwrap();
        assert!(parse_authenticated_request(&SECRET, &mut nonces, &valid, now).is_ok());
        assert_eq!(nonces.len(), 1);
    }

    #[test]
    fn start_and_reload_are_independently_hardened_after_authentication() {
        let config = b"secret: expected\nrules: [MATCH,DIRECT]\n".to_vec();
        let hash = Sha256::digest(&config).into();
        for request in [
            TunRequest::StartTun {
                config: config.clone(),
                config_sha256: hash,
            },
            TunRequest::ReloadTun {
                config: config.clone(),
                config_sha256: hash,
            },
        ] {
            let hardened = validate_request_config(&request).unwrap().unwrap();
            let value: serde_yaml_ng::Value = serde_yaml_ng::from_slice(&hardened.bytes).unwrap();
            assert_eq!(value["tun"]["enable"].as_bool(), Some(true));
        }
        assert!(validate_request_config(&TunRequest::GetStatus)
            .unwrap()
            .is_none());
    }

    #[test]
    fn authenticated_status_is_dispatched_once_and_signed_with_request_identity() {
        let now = Instant::now();
        let mut nonces = NonceWindow::new(Duration::from_secs(60), 256);
        let mut handler = FakeHandler::default();
        let request_frame = frame(TunRequest::GetStatus, [8; 16]);
        let request: clasht_tun_protocol::AuthenticatedRequest =
            serde_json::from_slice(decode_frame(&request_frame).unwrap()).unwrap();

        let result =
            dispatch_authenticated_frame(&SECRET, &mut nonces, &request_frame, now, &mut handler)
                .unwrap();
        let response = response(&result);
        assert!(verify_response(&SECRET, &response).is_ok());
        assert_eq!(response.request_id, request.request_id);
        assert_ne!(response.nonce, request.nonce);
        assert_eq!(handler.calls, [ValidatedTunRequest::GetStatus]);
    }

    #[test]
    fn invalid_authenticated_config_returns_signed_rejection_without_calling_handler() {
        let now = Instant::now();
        let mut nonces = NonceWindow::new(Duration::from_secs(60), 256);
        let mut handler = FakeHandler::default();
        let request = frame(
            TunRequest::StartTun {
                config: b"secret: expected\n".to_vec(),
                config_sha256: [0; 32],
            },
            [9; 16],
        );

        let result =
            dispatch_authenticated_frame(&SECRET, &mut nonces, &request, now, &mut handler)
                .unwrap();
        let response = response(&result);
        assert_eq!(
            verify_response(&SECRET, &response).unwrap(),
            &TunResponse::Rejected {
                code: ServiceErrorCode::InvalidConfig
            }
        );
        assert!(handler.calls.is_empty());
    }

    #[test]
    fn malformed_routing_bundle_is_rejected_before_the_handler() {
        let now = Instant::now();
        let mut nonces = NonceWindow::new(Duration::from_secs(60), 256);
        let mut handler = FakeHandler::default();
        let request = frame(
            TunRequest::InstallRoutingBundle {
                bundle_base64: "not-base64".into(),
                bundle_sha256: [0; 32],
                version: "2026-08-07.0100".into(),
                manifest_signature: "signature".into(),
                allow_downgrade: false,
            },
            [10; 16],
        );

        let result =
            dispatch_authenticated_frame(&SECRET, &mut nonces, &request, now, &mut handler)
                .unwrap();
        assert_eq!(
            verify_response(&SECRET, &response(&result)).unwrap(),
            &TunResponse::Rejected {
                code: ServiceErrorCode::RoutingAssetsInvalid
            }
        );
        assert!(handler.calls.is_empty());
    }

    #[test]
    fn handler_receives_only_the_hardened_config_and_replay_runs_nothing_twice() {
        let now = Instant::now();
        let mut nonces = NonceWindow::new(Duration::from_secs(60), 256);
        let mut handler = FakeHandler::default();
        let config = b"secret: expected\ntun:\n  enable: false\n  device: attacker\n".to_vec();
        let hash = Sha256::digest(&config).into();
        let request = frame(
            TunRequest::ReloadTun {
                config,
                config_sha256: hash,
            },
            [10; 16],
        );

        dispatch_authenticated_frame(&SECRET, &mut nonces, &request, now, &mut handler).unwrap();
        assert!(matches!(
            &handler.calls[0],
            ValidatedTunRequest::ReloadTun(config)
                if serde_yaml_ng::from_slice::<serde_yaml_ng::Value>(&config.bytes).unwrap()["tun"]["device"].is_null()
        ));
        assert!(matches!(
            dispatch_authenticated_frame(&SECRET, &mut nonces, &request, now, &mut handler),
            Err(IpcError::Protocol(ProtocolError::ReplayDetected))
        ));
        assert_eq!(handler.calls.len(), 1);
    }
}
