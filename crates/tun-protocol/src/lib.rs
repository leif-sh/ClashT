use std::{
    collections::{HashSet, VecDeque},
    time::{Duration, Instant},
};

use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;
use uuid::Uuid;

pub const PROTOCOL_VERSION: u16 = 2;
pub const MAX_FRAME_BYTES: usize = 24 * 1024 * 1024;
pub const MAX_ROUTING_BUNDLE_BYTES: usize = 16 * 1024 * 1024;
pub const NONCE_BYTES: usize = 16;
pub const MAC_BYTES: usize = 32;
pub const PIPE_NAME: &str = r"\\.\pipe\clashT.tun.v2";
pub const IPC_IO_TIMEOUT: Duration = Duration::from_secs(5);
pub const IPC_REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
pub const NONCE_TTL: Duration = Duration::from_secs(60);
pub const NONCE_CAPACITY: usize = 256;
pub const SERVICE_DATA_DIRECTORY: &str = "clashT";
pub const IPC_SECRET_FILE: &str = "service.secret";

type HmacSha256 = Hmac<Sha256>;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AuthenticatedRequest {
    pub protocol_version: u16,
    pub request_id: Uuid,
    pub nonce: [u8; NONCE_BYTES],
    pub body: TunRequest,
    pub mac: [u8; MAC_BYTES],
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AuthenticatedResponse {
    pub protocol_version: u16,
    pub request_id: Uuid,
    pub nonce: [u8; NONCE_BYTES],
    pub body: TunResponse,
    pub mac: [u8; MAC_BYTES],
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(
    deny_unknown_fields,
    tag = "type",
    content = "payload",
    rename_all = "snake_case"
)]
pub enum TunRequest {
    GetStatus,
    StartTun {
        config: Vec<u8>,
        config_sha256: [u8; 32],
    },
    ReloadTun {
        config: Vec<u8>,
        config_sha256: [u8; 32],
    },
    StopTun {
        reason: StopReason,
    },
    RepairNetworkState,
    InstallRoutingBundle {
        bundle_base64: String,
        bundle_sha256: [u8; 32],
        version: String,
        manifest_signature: String,
        allow_downgrade: bool,
    },
    PrepareServiceUpgrade,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StopReason {
    User,
    AppExit,
    Update,
    ServiceUpgrade,
    Recovery,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(
    deny_unknown_fields,
    tag = "type",
    content = "payload",
    rename_all = "snake_case"
)]
pub enum TunResponse {
    Status(ServiceStatus),
    Accepted { operation_id: Uuid },
    Completed(ServiceStatus),
    Rejected { code: ServiceErrorCode },
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ServicePhase {
    Stopped,
    Starting,
    Running,
    Reloading,
    Stopping,
    Recovering,
    RecoveryRequired,
    VersionMismatch,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TunComponentState {
    pub client_version: String,
    pub service_version: String,
    pub service_registered: bool,
    pub service_binary_valid: bool,
    pub mihomo_binary_valid: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ServiceStatus {
    pub protocol_version: u16,
    pub service_version: String,
    pub core_version: String,
    pub routing_assets_version: String,
    pub phase: ServicePhase,
    pub active_lease: Option<Uuid>,
    pub recovery_attempts: u8,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ServiceErrorCode {
    AuthenticationFailed,
    ProtocolMismatch,
    InvalidConfig,
    CoreStartFailed,
    CoreStopFailed,
    NetworkCleanupFailed,
    RecoveryRequired,
    RoutingAssetsInvalid,
    RoutingAssetsVersionMismatch,
}

#[derive(Clone, Debug, Eq, Error, PartialEq)]
pub enum ProtocolError {
    #[error("protocol version mismatch")]
    ProtocolMismatch,
    #[error("message authentication failed")]
    AuthenticationFailed,
    #[error("IPC secret must contain exactly 32 bytes")]
    InvalidSecret,
    #[error("nonce has already been used")]
    ReplayDetected,
    #[error("nonce replay window is full")]
    NonceWindowFull,
    #[error("frame exceeds the protocol size limit")]
    FrameTooLarge,
    #[error("frame is incomplete")]
    TruncatedFrame,
    #[error("frame has trailing bytes")]
    InvalidFrameLength,
    #[error("protocol message could not be serialized")]
    SerializationFailed,
}

pub fn sign_request(
    secret: &[u8],
    request_id: Uuid,
    nonce: [u8; NONCE_BYTES],
    body: TunRequest,
) -> Result<AuthenticatedRequest, ProtocolError> {
    let mac = message_mac(secret, PROTOCOL_VERSION, request_id, &nonce, &body)?;
    Ok(AuthenticatedRequest {
        protocol_version: PROTOCOL_VERSION,
        request_id,
        nonce,
        body,
        mac,
    })
}

pub fn verify_request<'a>(
    secret: &[u8],
    request: &'a AuthenticatedRequest,
) -> Result<&'a TunRequest, ProtocolError> {
    verify_message(
        secret,
        request.protocol_version,
        request.request_id,
        &request.nonce,
        &request.body,
        &request.mac,
    )?;
    Ok(&request.body)
}

pub fn sign_response(
    secret: &[u8],
    request_id: Uuid,
    nonce: [u8; NONCE_BYTES],
    body: TunResponse,
) -> Result<AuthenticatedResponse, ProtocolError> {
    let mac = message_mac(secret, PROTOCOL_VERSION, request_id, &nonce, &body)?;
    Ok(AuthenticatedResponse {
        protocol_version: PROTOCOL_VERSION,
        request_id,
        nonce,
        body,
        mac,
    })
}

pub fn verify_response<'a>(
    secret: &[u8],
    response: &'a AuthenticatedResponse,
) -> Result<&'a TunResponse, ProtocolError> {
    verify_message(
        secret,
        response.protocol_version,
        response.request_id,
        &response.nonce,
        &response.body,
        &response.mac,
    )?;
    Ok(&response.body)
}

fn verify_message<T: Serialize>(
    secret: &[u8],
    protocol_version: u16,
    request_id: Uuid,
    nonce: &[u8; NONCE_BYTES],
    body: &T,
    expected_mac: &[u8; MAC_BYTES],
) -> Result<(), ProtocolError> {
    if protocol_version != PROTOCOL_VERSION {
        return Err(ProtocolError::ProtocolMismatch);
    }
    validate_secret(secret)?;
    let canonical = canonical_bytes(protocol_version, request_id, nonce, body)?;
    let mut mac =
        HmacSha256::new_from_slice(secret).map_err(|_| ProtocolError::AuthenticationFailed)?;
    mac.update(&canonical);
    mac.verify_slice(expected_mac)
        .map_err(|_| ProtocolError::AuthenticationFailed)
}

fn message_mac<T: Serialize>(
    secret: &[u8],
    protocol_version: u16,
    request_id: Uuid,
    nonce: &[u8; NONCE_BYTES],
    body: &T,
) -> Result<[u8; MAC_BYTES], ProtocolError> {
    validate_secret(secret)?;
    let canonical = canonical_bytes(protocol_version, request_id, nonce, body)?;
    let mut mac =
        HmacSha256::new_from_slice(secret).map_err(|_| ProtocolError::AuthenticationFailed)?;
    mac.update(&canonical);
    Ok(mac.finalize().into_bytes().into())
}

fn validate_secret(secret: &[u8]) -> Result<(), ProtocolError> {
    if secret.len() == MAC_BYTES {
        Ok(())
    } else {
        Err(ProtocolError::InvalidSecret)
    }
}

// HMAC 只覆盖稳定字段和正文哈希，避免 JSON 外层字段顺序影响认证结果，也避免把 mac 自身纳入签名。
fn canonical_bytes<T: Serialize>(
    protocol_version: u16,
    request_id: Uuid,
    nonce: &[u8; NONCE_BYTES],
    body: &T,
) -> Result<Vec<u8>, ProtocolError> {
    let body = serde_json::to_vec(body).map_err(|_| ProtocolError::SerializationFailed)?;
    let body_hash = Sha256::digest(body);
    let mut canonical = Vec::with_capacity(2 + 16 + NONCE_BYTES + body_hash.len());
    canonical.extend_from_slice(&protocol_version.to_le_bytes());
    canonical.extend_from_slice(request_id.as_bytes());
    canonical.extend_from_slice(nonce);
    canonical.extend_from_slice(&body_hash);
    Ok(canonical)
}

#[derive(Debug)]
pub struct NonceWindow {
    ttl: Duration,
    capacity: usize,
    order: VecDeque<([u8; NONCE_BYTES], Instant)>,
    active: HashSet<[u8; NONCE_BYTES]>,
}

impl NonceWindow {
    pub fn new(ttl: Duration, capacity: usize) -> Self {
        Self {
            ttl,
            capacity: capacity.max(1),
            order: VecDeque::new(),
            active: HashSet::new(),
        }
    }

    // 校验与记录必须是同一个可变操作，防止并发调用方先检查后插入时形成重放窗口。
    pub fn check_and_record(
        &mut self,
        nonce: [u8; NONCE_BYTES],
        now: Instant,
    ) -> Result<(), ProtocolError> {
        self.remove_expired(now);
        if self.active.contains(&nonce) {
            return Err(ProtocolError::ReplayDetected);
        }
        if self.order.len() >= self.capacity {
            return Err(ProtocolError::NonceWindowFull);
        }
        self.order.push_back((nonce, now));
        self.active.insert(nonce);
        Ok(())
    }

    pub fn len(&self) -> usize {
        self.order.len()
    }

    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }

    fn remove_expired(&mut self, now: Instant) {
        while self.order.front().is_some_and(|(_, recorded_at)| {
            now.checked_duration_since(*recorded_at)
                .is_some_and(|age| age > self.ttl)
        }) {
            if let Some((expired, _)) = self.order.pop_front() {
                self.active.remove(&expired);
            }
        }
    }
}

pub fn encode_frame(payload: &[u8]) -> Result<Vec<u8>, ProtocolError> {
    if payload.len() > MAX_FRAME_BYTES {
        return Err(ProtocolError::FrameTooLarge);
    }
    let length = u32::try_from(payload.len()).map_err(|_| ProtocolError::FrameTooLarge)?;
    let mut frame = Vec::with_capacity(4 + payload.len());
    frame.extend_from_slice(&length.to_le_bytes());
    frame.extend_from_slice(payload);
    Ok(frame)
}

pub fn decode_frame(frame: &[u8]) -> Result<&[u8], ProtocolError> {
    let prefix: [u8; 4] = frame
        .get(..4)
        .ok_or(ProtocolError::TruncatedFrame)?
        .try_into()
        .map_err(|_| ProtocolError::TruncatedFrame)?;
    let length = u32::from_le_bytes(prefix) as usize;
    if length > MAX_FRAME_BYTES {
        return Err(ProtocolError::FrameTooLarge);
    }
    let payload = frame.get(4..).ok_or(ProtocolError::TruncatedFrame)?;
    match payload.len().cmp(&length) {
        std::cmp::Ordering::Less => Err(ProtocolError::TruncatedFrame),
        std::cmp::Ordering::Greater => Err(ProtocolError::InvalidFrameLength),
        std::cmp::Ordering::Equal => Ok(payload),
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use uuid::Uuid;

    use super::{
        decode_frame, encode_frame, sign_request, sign_response, verify_request, verify_response,
        NonceWindow, ProtocolError, ServiceErrorCode, TunRequest, TunResponse, IPC_IO_TIMEOUT,
        IPC_REQUEST_TIMEOUT, MAX_FRAME_BYTES, NONCE_CAPACITY, NONCE_TTL, PIPE_NAME,
        PROTOCOL_VERSION,
    };

    const SECRET: [u8; 32] = [0x5a; 32];

    #[test]
    fn signed_request_round_trips_and_detects_tampering() {
        let request = sign_request(
            &SECRET,
            Uuid::parse_str("018f7a37-6f8e-7d2a-97d1-47ee32ff1790").unwrap(),
            [0x11; 16],
            TunRequest::GetStatus,
        )
        .unwrap();

        assert_eq!(
            verify_request(&SECRET, &request).unwrap(),
            &TunRequest::GetStatus
        );

        let mut tampered = request;
        tampered.protocol_version = PROTOCOL_VERSION + 1;
        assert_eq!(
            verify_request(&SECRET, &tampered),
            Err(ProtocolError::ProtocolMismatch)
        );

        let request =
            sign_request(&SECRET, Uuid::new_v4(), [0x22; 16], TunRequest::GetStatus).unwrap();
        assert_eq!(
            verify_request(&[0x6b; 32], &request),
            Err(ProtocolError::AuthenticationFailed)
        );
    }

    #[test]
    fn signed_response_is_bound_to_request_id_and_body() {
        let request_id = Uuid::new_v4();
        let mut response = sign_response(
            &SECRET,
            request_id,
            [0x44; 16],
            TunResponse::Rejected {
                code: ServiceErrorCode::RecoveryRequired,
            },
        )
        .unwrap();

        assert!(verify_response(&SECRET, &response).is_ok());
        response.request_id = Uuid::new_v4();
        assert_eq!(
            verify_response(&SECRET, &response),
            Err(ProtocolError::AuthenticationFailed)
        );
    }

    #[test]
    fn request_json_rejects_unknown_fields() {
        let value = serde_json::json!({
            "protocol_version": PROTOCOL_VERSION,
            "request_id": Uuid::nil(),
            "nonce": vec![0; 16],
            "body": { "type": "get_status" },
            "mac": vec![0; 32],
            "unexpected": true
        });

        assert!(serde_json::from_value::<super::AuthenticatedRequest>(value).is_err());

        let nested = serde_json::json!({
            "protocol_version": PROTOCOL_VERSION,
            "request_id": Uuid::nil(),
            "nonce": vec![0; 16],
            "body": {
                "type": "stop_tun",
                "payload": { "reason": "user", "command": "unexpected" }
            },
            "mac": vec![0; 32]
        });
        assert!(serde_json::from_value::<super::AuthenticatedRequest>(nested).is_err());
    }

    #[test]
    fn signing_requires_an_exact_32_byte_secret() {
        assert_eq!(
            sign_request(&[1; 31], Uuid::new_v4(), [1; 16], TunRequest::GetStatus),
            Err(ProtocolError::InvalidSecret)
        );
    }

    #[test]
    fn shared_transport_limits_match_the_service_contract() {
        assert_eq!(PIPE_NAME, r"\\.\pipe\clashT.tun.v2");
        assert_eq!(IPC_IO_TIMEOUT, Duration::from_secs(5));
        assert_eq!(IPC_REQUEST_TIMEOUT, Duration::from_secs(15));
        assert_eq!(NONCE_TTL, Duration::from_secs(60));
        assert_eq!(NONCE_CAPACITY, 256);
    }

    #[test]
    fn nonce_window_rejects_replay_expires_entries_and_stays_bounded() {
        let now = Instant::now();
        let mut window = NonceWindow::new(Duration::from_secs(60), 2);

        assert!(window.check_and_record([1; 16], now).is_ok());
        assert_eq!(
            window.check_and_record([1; 16], now),
            Err(ProtocolError::ReplayDetected)
        );
        assert!(window.check_and_record([2; 16], now).is_ok());
        assert_eq!(
            window.check_and_record([3; 16], now),
            Err(ProtocolError::NonceWindowFull)
        );
        assert_eq!(window.len(), 2);
        assert!(window
            .check_and_record([1; 16], now + Duration::from_secs(61))
            .is_ok());
    }

    #[test]
    fn frame_round_trips_and_rejects_oversized_or_truncated_payloads() {
        let payload = br#"{"type":"get_status"}"#;
        let frame = encode_frame(payload).unwrap();
        assert_eq!(decode_frame(&frame).unwrap(), payload);

        assert_eq!(
            encode_frame(&vec![0; MAX_FRAME_BYTES + 1]),
            Err(ProtocolError::FrameTooLarge)
        );
        assert_eq!(
            decode_frame(&[4, 0, 0, 0, 1, 2]),
            Err(ProtocolError::TruncatedFrame)
        );
    }
}
