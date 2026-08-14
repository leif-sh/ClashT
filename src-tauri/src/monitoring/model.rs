use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const MAX_CONNECTIONS: usize = 2_000;
pub const MAX_TRAFFIC_SAMPLES: usize = 600;
pub const MAX_LOG_ENTRIES: usize = 2_000;

#[derive(Clone, Debug, Serialize)]
pub struct ApplicationResourceSnapshotDto {
    pub observed_at: DateTime<Utc>,
    pub cpu_percent: Option<f64>,
    pub memory_bytes: u64,
    pub total_memory_bytes: u64,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MonitoringStream {
    Traffic,
    Connections,
    CoreLogs,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StreamPhase {
    #[default]
    Idle,
    Connecting,
    Live,
    Reconnecting,
    Unavailable,
    Failed,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct MonitoringStatusDto {
    pub traffic: StreamPhase,
    pub connections: StreamPhase,
    pub core_logs: StreamPhase,
}

#[derive(Clone, Debug, Serialize)]
pub struct TrafficSampleDto {
    pub session_id: Uuid,
    pub sequence: u64,
    pub observed_at: DateTime<Utc>,
    pub upload_bytes_per_second: u64,
    pub download_bytes_per_second: u64,
    pub upload_total_bytes: u64,
    pub download_total_bytes: u64,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionNetwork {
    Tcp,
    Udp,
    Unknown,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RouteDecision {
    Direct,
    Proxy,
    Reject,
    #[default]
    Unknown,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct TrafficBucketDto {
    pub upload_bytes_per_second: u64,
    pub download_bytes_per_second: u64,
    pub upload_total_bytes: u64,
    pub download_total_bytes: u64,
    pub active_connections: u32,
}

#[derive(Clone, Debug, Serialize)]
pub struct RouteTrafficDto {
    pub session_id: Uuid,
    pub observed_at: DateTime<Utc>,
    pub direct: TrafficBucketDto,
    pub proxy: TrafficBucketDto,
    pub reject: TrafficBucketDto,
    pub unknown: TrafficBucketDto,
}

#[derive(Clone, Debug, Serialize)]
pub struct ConnectionSummaryDto {
    pub id: String,
    pub session_id: Uuid,
    pub started_at: Option<DateTime<Utc>>,
    pub network: ConnectionNetwork,
    pub inbound_type: String,
    pub source: String,
    pub destination: String,
    pub host: Option<String>,
    pub process_name: Option<String>,
    pub rule: Option<String>,
    pub rule_payload: Option<String>,
    pub route_decision: RouteDecision,
    pub outbound: Option<String>,
    pub chains: Vec<String>,
    pub upload_bytes: u64,
    pub download_bytes: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct ConnectionSnapshotDto {
    pub session_id: Uuid,
    pub sequence: u64,
    pub observed_at: DateTime<Utc>,
    pub total_count: u32,
    pub visible_count: u32,
    pub truncated: bool,
    pub route_traffic: RouteTrafficDto,
    pub connections: Vec<ConnectionSummaryDto>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CoreLogLevel {
    Debug,
    #[default]
    Info,
    Warning,
    Error,
}

#[derive(Clone, Debug, Serialize)]
pub struct CoreLogEntryDto {
    pub session_id: Uuid,
    pub sequence: u64,
    pub observed_at: DateTime<Utc>,
    pub level: CoreLogLevel,
    pub message: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct CoreLogBatchDto {
    pub session_id: Uuid,
    pub first_sequence: u64,
    pub last_sequence: u64,
    pub dropped_since_last_batch: u32,
    pub entries: Vec<CoreLogEntryDto>,
}

#[derive(Clone, Debug, Serialize)]
pub struct MonitoringSubscriptionDto {
    pub consumer_id: Uuid,
}

#[derive(Clone, Debug, Serialize)]
pub struct CloseAllConfirmationDto {
    pub confirmation_token: Uuid,
    pub session_id: Uuid,
    pub connection_count: u32,
}
