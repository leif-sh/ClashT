use std::time::Instant;

use clasht_tun_protocol::{
    decode_frame, verify_request, AuthenticatedRequest, NonceWindow, ProtocolError, TunRequest,
};

use crate::core::{harden_tun_config, CoreConfigError, ValidatedConfig};
use thiserror::Error;

#[derive(Debug, Eq, Error, PartialEq)]
pub enum IpcError {
    #[error(transparent)]
    Protocol(#[from] ProtocolError),
    #[error("IPC payload is not a valid authenticated request")]
    MalformedRequest,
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

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use clasht_tun_protocol::{encode_frame, sign_request, NonceWindow, ProtocolError, TunRequest};
    use sha2::{Digest, Sha256};
    use uuid::Uuid;

    use super::{parse_authenticated_request, validate_request_config, IpcError};

    const SECRET: [u8; 32] = [0x33; 32];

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
}
