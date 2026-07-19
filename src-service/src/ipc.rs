use std::time::Instant;

use clasht_tun_protocol::{
    decode_frame, verify_request, AuthenticatedRequest, NonceWindow, ProtocolError,
};
use thiserror::Error;

#[derive(Debug, Eq, Error, PartialEq)]
pub enum IpcError {
    #[error(transparent)]
    Protocol(#[from] ProtocolError),
    #[error("IPC payload is not a valid authenticated request")]
    MalformedRequest,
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
    use uuid::Uuid;

    use super::{parse_authenticated_request, IpcError};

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
}
