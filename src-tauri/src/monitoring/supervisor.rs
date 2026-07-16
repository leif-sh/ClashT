use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};

use chrono::{DateTime, Utc};
use serde_json::Value;
use tauri::{AppHandle, Emitter};
use tungstenite::{
    client::IntoClientRequest, connect, http::HeaderValue, stream::MaybeTlsStream,
    Error as WebSocketError, Message,
};
use uuid::Uuid;

use super::*;
use crate::{core::MihomoAdapter, error::AppError};

pub const STATUS_EVENT: &str = "monitoring://status-changed";
pub const TRAFFIC_EVENT: &str = "monitoring://traffic-sample";
pub const CONNECTIONS_EVENT: &str = "monitoring://connections-snapshot";
pub const CORE_LOG_EVENT: &str = "monitoring://core-log-batch";

#[derive(Default)]
struct State {
    status: MonitoringStatusDto,
    consumers: HashMap<Uuid, HashSet<MonitoringStream>>,
    traffic: VecDeque<TrafficSampleDto>,
    connections: Option<ConnectionSnapshotDto>,
    logs: VecDeque<CoreLogEntryDto>,
    log_bytes: usize,
    pending_logs: Vec<CoreLogEntryDto>,
    dropped_logs: u32,
    last_log_emit: Option<Instant>,
    log_level: CoreLogLevel,
    stops: HashMap<MonitoringStream, Arc<AtomicBool>>,
    close_all_tokens: HashMap<Uuid, (Uuid, Instant)>,
}

pub struct MonitoringSupervisor {
    state: Arc<Mutex<State>>,
}

impl Default for MonitoringSupervisor {
    fn default() -> Self {
        Self {
            state: Arc::new(Mutex::new(State::default())),
        }
    }
}

impl MonitoringSupervisor {
    pub fn mark_unavailable(&self, app: &AppHandle) {
        if let Ok(mut state) = self.state.lock() {
            for stop in state.stops.values() {
                stop.store(true, Ordering::Release);
            }
            state.stops.clear();
            state.connections = None;
            state.traffic.clear();
            state.logs.clear();
            state.log_bytes = 0;
            state.pending_logs.clear();
            state.status.traffic = StreamPhase::Unavailable;
            state.status.connections = StreamPhase::Unavailable;
            state.status.core_logs = StreamPhase::Unavailable;
            let status = state.status.clone();
            drop(state);
            let _ = app.emit(STATUS_EVENT, status);
        }
    }

    pub fn resume(&self, app: AppHandle, adapter: MihomoAdapter) -> Result<(), AppError> {
        let mut state = self.state.lock().map_err(|_| AppError::StateUnavailable)?;
        let requested = state
            .consumers
            .values()
            .flat_map(|streams| streams.iter().copied())
            .collect::<HashSet<_>>();
        for stream in requested {
            if state.stops.contains_key(&stream) {
                continue;
            }
            let stop = Arc::new(AtomicBool::new(false));
            state.stops.insert(stream, stop.clone());
            set_phase(&mut state.status, stream, StreamPhase::Connecting);
            spawn_worker(
                app.clone(),
                adapter.clone(),
                self.state.clone(),
                stream,
                stop,
            );
        }
        let status = state.status.clone();
        drop(state);
        let _ = app.emit(STATUS_EVENT, status);
        Ok(())
    }
    pub fn status(&self) -> Result<MonitoringStatusDto, AppError> {
        Ok(self
            .state
            .lock()
            .map_err(|_| AppError::StateUnavailable)?
            .status
            .clone())
    }
    pub fn traffic(&self) -> Result<Vec<TrafficSampleDto>, AppError> {
        Ok(self
            .state
            .lock()
            .map_err(|_| AppError::StateUnavailable)?
            .traffic
            .iter()
            .cloned()
            .collect())
    }
    pub fn connections(&self) -> Result<Option<ConnectionSnapshotDto>, AppError> {
        Ok(self
            .state
            .lock()
            .map_err(|_| AppError::StateUnavailable)?
            .connections
            .clone())
    }
    pub fn logs(&self) -> Result<Vec<CoreLogEntryDto>, AppError> {
        Ok(self
            .state
            .lock()
            .map_err(|_| AppError::StateUnavailable)?
            .logs
            .iter()
            .cloned()
            .collect())
    }

    pub fn start(
        &self,
        app: AppHandle,
        adapter: Option<MihomoAdapter>,
        streams: Vec<MonitoringStream>,
    ) -> Result<MonitoringSubscriptionDto, AppError> {
        let consumer_id = Uuid::new_v4();
        let requested = streams.into_iter().collect::<HashSet<_>>();
        if requested.is_empty() {
            return Err(AppError::MonitoringProtocolInvalid);
        }
        let mut state = self.state.lock().map_err(|_| AppError::StateUnavailable)?;
        state.consumers.insert(consumer_id, requested.clone());
        for stream in requested {
            let Some(adapter) = adapter.as_ref() else {
                set_phase(&mut state.status, stream, StreamPhase::Unavailable);
                continue;
            };
            if state.stops.contains_key(&stream) {
                continue;
            }
            let stop = Arc::new(AtomicBool::new(false));
            state.stops.insert(stream, stop.clone());
            set_phase(&mut state.status, stream, StreamPhase::Connecting);
            spawn_worker(
                app.clone(),
                adapter.clone(),
                self.state.clone(),
                stream,
                stop,
            );
        }
        let status = state.status.clone();
        drop(state);
        let _ = app.emit(STATUS_EVENT, status);
        Ok(MonitoringSubscriptionDto { consumer_id })
    }

    pub fn stop(&self, consumer_id: Uuid) -> Result<(), AppError> {
        let mut state = self.state.lock().map_err(|_| AppError::StateUnavailable)?;
        state
            .consumers
            .remove(&consumer_id)
            .ok_or(AppError::MonitoringConsumerNotFound)?;
        for stream in [
            MonitoringStream::Traffic,
            MonitoringStream::Connections,
            MonitoringStream::CoreLogs,
        ] {
            if !state
                .consumers
                .values()
                .any(|streams| streams.contains(&stream))
            {
                if let Some(stop) = state.stops.remove(&stream) {
                    stop.store(true, Ordering::Release);
                }
                set_phase(&mut state.status, stream, StreamPhase::Idle);
            }
        }
        Ok(())
    }

    pub fn set_log_level(&self, level: CoreLogLevel) -> Result<(), AppError> {
        self.state
            .lock()
            .map_err(|_| AppError::StateUnavailable)?
            .log_level = level;
        Ok(())
    }

    pub fn prepare_close_all(&self, session_id: Uuid) -> Result<CloseAllConfirmationDto, AppError> {
        let mut state = self.state.lock().map_err(|_| AppError::StateUnavailable)?;
        let snapshot = state
            .connections
            .as_ref()
            .ok_or(AppError::ConnectionNotFound)?;
        if snapshot.session_id != session_id {
            return Err(AppError::MonitoringSessionStale);
        }
        let connection_count = snapshot.total_count;
        let token = Uuid::new_v4();
        state
            .close_all_tokens
            .retain(|_, (_, created)| created.elapsed() < Duration::from_secs(30));
        state
            .close_all_tokens
            .insert(token, (session_id, Instant::now()));
        Ok(CloseAllConfirmationDto {
            confirmation_token: token,
            session_id,
            connection_count,
        })
    }

    pub fn consume_close_all(&self, session_id: Uuid, token: Uuid) -> Result<(), AppError> {
        let mut state = self.state.lock().map_err(|_| AppError::StateUnavailable)?;
        let (expected_session, created) = state
            .close_all_tokens
            .remove(&token)
            .ok_or(AppError::ConnectionConfirmationInvalid)?;
        if expected_session != session_id || created.elapsed() >= Duration::from_secs(30) {
            return Err(AppError::ConnectionConfirmationInvalid);
        }
        if state
            .connections
            .as_ref()
            .is_none_or(|snapshot| snapshot.session_id != session_id)
        {
            return Err(AppError::MonitoringSessionStale);
        }
        Ok(())
    }
}

fn set_phase(status: &mut MonitoringStatusDto, stream: MonitoringStream, phase: StreamPhase) {
    match stream {
        MonitoringStream::Traffic => status.traffic = phase,
        MonitoringStream::Connections => status.connections = phase,
        MonitoringStream::CoreLogs => status.core_logs = phase,
    }
}

fn spawn_worker(
    app: AppHandle,
    adapter: MihomoAdapter,
    state: Arc<Mutex<State>>,
    stream: MonitoringStream,
    stop: Arc<AtomicBool>,
) {
    thread::spawn(move || {
        let mut delay = 1u64;
        while !stop.load(Ordering::Acquire) {
            let level = state.lock().ok().map(|s| s.log_level).unwrap_or_default();
            let endpoint = match stream {
                MonitoringStream::Traffic => "traffic".to_string(),
                MonitoringStream::Connections => "connections".to_string(),
                MonitoringStream::CoreLogs => format!("logs?level={}", log_level_name(level)),
            };
            let mut request = match adapter.websocket_request(&endpoint) {
                Ok(url) => match url.into_client_request() {
                    Ok(r) => r,
                    Err(_) => break,
                },
                Err(_) => break,
            };
            let auth = format!("Bearer {}", adapter.secret());
            if let Ok(value) = HeaderValue::from_str(&auth) {
                request.headers_mut().insert("Authorization", value);
            }
            match connect(request) {
                Ok((mut socket, _)) => {
                    let session = Uuid::new_v4();
                    let mut sequence = 0u64;
                    if let MaybeTlsStream::Plain(stream) = socket.get_mut() {
                        let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
                    }
                    delay = 1;
                    update_phase(&app, &state, stream, StreamPhase::Live);
                    while !stop.load(Ordering::Acquire) {
                        if stream == MonitoringStream::CoreLogs
                            && state
                                .lock()
                                .ok()
                                .is_some_and(|guard| guard.log_level != level)
                        {
                            break;
                        }
                        let message = match socket.read() {
                            Ok(message) => message,
                            Err(WebSocketError::Io(error))
                                if matches!(
                                    error.kind(),
                                    std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                                ) =>
                            {
                                flush_pending_logs(&app, &state, session, sequence, false);
                                continue;
                            }
                            Err(_) => break,
                        };
                        match message {
                            Message::Text(text) => {
                                if text.len() > 2 * 1024 * 1024 {
                                    update_phase(&app, &state, stream, StreamPhase::Failed);
                                    return;
                                }
                                sequence = sequence.saturating_add(1);
                                if handle_message(
                                    &app,
                                    &state,
                                    stream,
                                    session,
                                    sequence,
                                    text.as_ref(),
                                )
                                .is_err()
                                {
                                    update_phase(&app, &state, stream, StreamPhase::Failed);
                                    return;
                                }
                                if stream == MonitoringStream::CoreLogs
                                    && state
                                        .lock()
                                        .ok()
                                        .is_some_and(|guard| guard.log_level != level)
                                {
                                    break;
                                }
                            }
                            Message::Ping(_) | Message::Pong(_) => {}
                            Message::Close(_) => break,
                            Message::Binary(_) | Message::Frame(_) => {
                                update_phase(&app, &state, stream, StreamPhase::Failed);
                                return;
                            }
                        }
                    }
                    flush_pending_logs(&app, &state, session, sequence, true);
                }
                Err(_) => update_phase(&app, &state, stream, StreamPhase::Reconnecting),
            }
            if !stop.load(Ordering::Acquire) {
                update_phase(&app, &state, stream, StreamPhase::Reconnecting);
            }
            for _ in 0..delay * 10 {
                if stop.load(Ordering::Acquire) {
                    return;
                }
                thread::sleep(Duration::from_millis(100));
            }
            delay = (delay * 2).min(30);
        }
    });
}

fn update_phase(
    app: &AppHandle,
    state: &Arc<Mutex<State>>,
    stream: MonitoringStream,
    phase: StreamPhase,
) {
    if let Ok(mut state) = state.lock() {
        set_phase(&mut state.status, stream, phase);
        let status = state.status.clone();
        drop(state);
        let _ = app.emit(STATUS_EVENT, status);
    }
}

fn handle_message(
    app: &AppHandle,
    state: &Arc<Mutex<State>>,
    stream: MonitoringStream,
    session: Uuid,
    sequence: u64,
    text: &str,
) -> Result<(), AppError> {
    let value: Value =
        serde_json::from_str(text).map_err(|_| AppError::MonitoringProtocolInvalid)?;
    match stream {
        MonitoringStream::Traffic => {
            let mut state = state.lock().map_err(|_| AppError::StateUnavailable)?;
            let (upload_total_bytes, download_total_bytes) = state
                .connections
                .as_ref()
                .map(|snapshot| {
                    snapshot
                        .connections
                        .iter()
                        .fold((0u64, 0u64), |totals, item| {
                            (
                                totals.0.saturating_add(item.upload_bytes),
                                totals.1.saturating_add(item.download_bytes),
                            )
                        })
                })
                .unwrap_or((
                    uint_optional(&value, "upTotal"),
                    uint_optional(&value, "downTotal"),
                ));
            let sample = TrafficSampleDto {
                session_id: session,
                sequence,
                observed_at: Utc::now(),
                upload_bytes_per_second: uint(&value, "up")?,
                download_bytes_per_second: uint(&value, "down")?,
                upload_total_bytes,
                download_total_bytes,
            };
            store_traffic(&mut state, sample.clone());
            drop(state);
            let _ = app.emit(TRAFFIC_EVENT, sample);
        }
        MonitoringStream::Connections => {
            let snapshot = normalize_connection_snapshot(&value, session, sequence)?;
            state
                .lock()
                .map_err(|_| AppError::StateUnavailable)?
                .connections = Some(snapshot.clone());
            let _ = app.emit(CONNECTIONS_EVENT, snapshot);
        }
        MonitoringStream::CoreLogs => {
            let raw = value
                .get("payload")
                .or_else(|| value.get("message"))
                .and_then(Value::as_str)
                .ok_or(AppError::MonitoringProtocolInvalid)?;
            let message = redact(&raw.chars().take(16 * 1024).collect::<String>());
            let level = parse_level(value.get("type").and_then(Value::as_str));
            let entry = CoreLogEntryDto {
                session_id: session,
                sequence,
                observed_at: Utc::now(),
                level,
                message,
            };
            let mut guard = state.lock().map_err(|_| AppError::StateUnavailable)?;
            store_log(&mut guard, entry.clone());
            guard.pending_logs.push(entry);
            let should_emit = guard.pending_logs.len() >= 50
                || guard
                    .last_log_emit
                    .is_none_or(|last| last.elapsed() >= Duration::from_millis(200));
            if should_emit {
                let entries = std::mem::take(&mut guard.pending_logs);
                let batch = CoreLogBatchDto {
                    session_id: session,
                    first_sequence: entries.first().map_or(sequence, |item| item.sequence),
                    last_sequence: entries.last().map_or(sequence, |item| item.sequence),
                    dropped_since_last_batch: std::mem::take(&mut guard.dropped_logs),
                    entries,
                };
                guard.last_log_emit = Some(Instant::now());
                drop(guard);
                let _ = app.emit(CORE_LOG_EVENT, batch);
            }
        }
    }
    Ok(())
}

fn store_traffic(state: &mut State, sample: TrafficSampleDto) {
    if state.traffic.len() == MAX_TRAFFIC_SAMPLES {
        state.traffic.pop_front();
    }
    state.traffic.push_back(sample);
}

fn store_log(state: &mut State, entry: CoreLogEntryDto) {
    let entry_bytes = entry.message.len();
    while state.logs.len() >= MAX_LOG_ENTRIES
        || state.log_bytes.saturating_add(entry_bytes) > 8 * 1024 * 1024
    {
        let Some(removed) = state.logs.pop_front() else {
            break;
        };
        state.log_bytes = state.log_bytes.saturating_sub(removed.message.len());
        state.dropped_logs = state.dropped_logs.saturating_add(1);
    }
    state.log_bytes = state.log_bytes.saturating_add(entry_bytes);
    state.logs.push_back(entry);
}

fn normalize_connection_snapshot(
    value: &Value,
    session_id: Uuid,
    sequence: u64,
) -> Result<ConnectionSnapshotDto, AppError> {
    let empty = Vec::new();
    let entries = match value.get("connections") {
        Some(Value::Array(entries)) => entries,
        Some(Value::Null) => &empty,
        _ => return Err(AppError::MonitoringProtocolInvalid),
    };
    let total_count = entries.len() as u32;
    let mut connections = entries
        .iter()
        .filter_map(|value| parse_connection(value, session_id))
        .collect::<Vec<_>>();
    connections.sort_by_key(|item| {
        std::cmp::Reverse(item.upload_bytes.saturating_add(item.download_bytes))
    });
    connections.truncate(MAX_CONNECTIONS);
    Ok(ConnectionSnapshotDto {
        session_id,
        sequence,
        observed_at: Utc::now(),
        total_count,
        visible_count: connections.len() as u32,
        truncated: entries.len() > MAX_CONNECTIONS,
        connections,
    })
}

fn flush_pending_logs(
    app: &AppHandle,
    state: &Arc<Mutex<State>>,
    session: Uuid,
    sequence: u64,
    force: bool,
) {
    let Ok(mut guard) = state.lock() else { return };
    if guard.pending_logs.is_empty()
        || (!force
            && guard
                .last_log_emit
                .is_some_and(|last| last.elapsed() < Duration::from_millis(200)))
    {
        return;
    }
    let entries = std::mem::take(&mut guard.pending_logs);
    let batch = CoreLogBatchDto {
        session_id: session,
        first_sequence: entries.first().map_or(sequence, |item| item.sequence),
        last_sequence: entries.last().map_or(sequence, |item| item.sequence),
        dropped_since_last_batch: std::mem::take(&mut guard.dropped_logs),
        entries,
    };
    guard.last_log_emit = Some(Instant::now());
    drop(guard);
    let _ = app.emit(CORE_LOG_EVENT, batch);
}

fn uint(value: &Value, key: &str) -> Result<u64, AppError> {
    value
        .get(key)
        .and_then(Value::as_u64)
        .ok_or(AppError::MonitoringProtocolInvalid)
}
fn uint_optional(value: &Value, key: &str) -> u64 {
    value.get(key).and_then(Value::as_u64).unwrap_or(0)
}
fn bounded(value: Option<&str>) -> String {
    value
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control())
        .take(512)
        .collect()
}
fn port(value: Option<&Value>) -> String {
    value
        .and_then(|value| {
            value
                .as_str()
                .map(str::to_owned)
                .or_else(|| value.as_u64().map(|number| number.to_string()))
        })
        .unwrap_or_default()
}
fn parse_connection(value: &Value, session_id: Uuid) -> Option<ConnectionSummaryDto> {
    let metadata = value.get("metadata")?;
    let id = bounded(value.get("id")?.as_str());
    if id.is_empty() || id.len() > 256 {
        return None;
    }
    let process = metadata
        .get("process")
        .and_then(Value::as_str)
        .and_then(|p| std::path::Path::new(p).file_name())
        .and_then(|p| p.to_str())
        .map(|p| bounded(Some(p)));
    Some(ConnectionSummaryDto {
        id,
        session_id,
        started_at: value
            .get("start")
            .and_then(Value::as_str)
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
            .map(|d| d.with_timezone(&Utc)),
        network: match metadata
            .get("network")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_ascii_lowercase()
            .as_str()
        {
            "tcp" => ConnectionNetwork::Tcp,
            "udp" => ConnectionNetwork::Udp,
            _ => ConnectionNetwork::Unknown,
        },
        inbound_type: bounded(metadata.get("type").and_then(Value::as_str)),
        source: format!(
            "{}:{}",
            bounded(metadata.get("sourceIP").and_then(Value::as_str)),
            port(metadata.get("sourcePort"))
        ),
        destination: format!(
            "{}:{}",
            bounded(metadata.get("destinationIP").and_then(Value::as_str)),
            port(metadata.get("destinationPort"))
        ),
        host: metadata
            .get("host")
            .and_then(Value::as_str)
            .map(|s| bounded(Some(s))),
        process_name: process,
        rule: value
            .get("rule")
            .and_then(Value::as_str)
            .map(|s| bounded(Some(s))),
        chains: value
            .get("chains")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .take(32)
                    .map(|s| bounded(Some(s)))
                    .collect()
            })
            .unwrap_or_default(),
        upload_bytes: uint_optional(value, "upload"),
        download_bytes: uint_optional(value, "download"),
    })
}
fn parse_level(value: Option<&str>) -> CoreLogLevel {
    match value.unwrap_or_default().to_ascii_lowercase().as_str() {
        "debug" => CoreLogLevel::Debug,
        "warning" | "warn" => CoreLogLevel::Warning,
        "error" | "fatal" => CoreLogLevel::Error,
        _ => CoreLogLevel::Info,
    }
}
fn log_level_name(level: CoreLogLevel) -> &'static str {
    match level {
        CoreLogLevel::Debug => "debug",
        CoreLogLevel::Info => "info",
        CoreLogLevel::Warning => "warning",
        CoreLogLevel::Error => "error",
    }
}
fn redact(value: &str) -> String {
    value
        .split_whitespace()
        .map(|part| {
            if part.contains("://")
                || part.to_ascii_lowercase().contains("password")
                || part.to_ascii_lowercase().contains("token")
                || part.to_ascii_lowercase().contains("secret")
            {
                "[REDACTED]"
            } else {
                part
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn redacts_sensitive_log_fragments() {
        assert_eq!(
            redact("connect https://user:pass@example.com token=abc"),
            "connect [REDACTED] [REDACTED]"
        );
    }

    #[test]
    fn normalizes_connection_without_exposing_process_path() {
        let session = Uuid::new_v4();
        let value = serde_json::json!({
            "id": "stable-id", "start": "2026-07-16T00:00:00Z", "upload": 12, "download": 34,
            "rule": "MATCH", "chains": ["Proxy"],
            "metadata": { "network": "tcp", "type": "Mixed", "sourceIP": "127.0.0.1", "sourcePort": 1234, "destinationIP": "1.1.1.1", "destinationPort": 443, "host": "example.com", "process": "C:\\Users\\private\\browser.exe" }
        });
        let parsed = parse_connection(&value, session).unwrap();
        assert_eq!(parsed.process_name.as_deref(), Some("browser.exe"));
        assert_eq!(parsed.source, "127.0.0.1:1234");
        assert!(!parsed.process_name.unwrap().contains("Users"));
    }

    #[test]
    fn rejects_invalid_connection_ids() {
        let value = serde_json::json!({ "id": "\n", "metadata": {} });
        assert!(parse_connection(&value, Uuid::new_v4()).is_none());
    }

    #[test]
    fn simulated_hour_and_high_load_buffers_remain_bounded() {
        let mut state = State::default();
        let session = Uuid::new_v4();
        for sequence in 0..3_600 {
            store_traffic(
                &mut state,
                TrafficSampleDto {
                    session_id: session,
                    sequence,
                    observed_at: Utc::now(),
                    upload_bytes_per_second: sequence,
                    download_bytes_per_second: sequence,
                    upload_total_bytes: sequence,
                    download_total_bytes: sequence,
                },
            );
        }
        for sequence in 0..10_000 {
            store_log(
                &mut state,
                CoreLogEntryDto {
                    session_id: session,
                    sequence,
                    observed_at: Utc::now(),
                    level: CoreLogLevel::Info,
                    message: "bounded".repeat(64),
                },
            );
        }
        assert_eq!(state.traffic.len(), MAX_TRAFFIC_SAMPLES);
        assert_eq!(state.logs.len(), MAX_LOG_ENTRIES);
        assert!(state.log_bytes <= 8 * 1024 * 1024);
    }

    #[test]
    fn oversized_connection_snapshots_keep_the_busiest_two_thousand() {
        let connections = (0..2_500).map(|index| serde_json::json!({ "id": format!("id-{index}"), "upload": index, "download": index, "metadata": {} })).collect::<Vec<_>>();
        let snapshot = normalize_connection_snapshot(
            &serde_json::json!({ "connections": connections }),
            Uuid::new_v4(),
            1,
        )
        .unwrap();
        assert_eq!(snapshot.total_count, 2_500);
        assert_eq!(snapshot.visible_count, 2_000);
        assert!(snapshot.truncated);
        assert_eq!(snapshot.connections[0].id, "id-2499");
    }

    #[test]
    fn close_all_confirmation_is_session_bound_and_single_use() {
        let supervisor = MonitoringSupervisor::default();
        let session = Uuid::new_v4();
        supervisor.state.lock().unwrap().connections = Some(ConnectionSnapshotDto {
            session_id: session,
            sequence: 1,
            observed_at: Utc::now(),
            total_count: 2,
            visible_count: 2,
            truncated: false,
            connections: Vec::new(),
        });
        let confirmation = supervisor.prepare_close_all(session).unwrap();
        assert_eq!(confirmation.connection_count, 2);
        supervisor
            .consume_close_all(session, confirmation.confirmation_token)
            .unwrap();
        assert!(matches!(
            supervisor.consume_close_all(session, confirmation.confirmation_token),
            Err(AppError::ConnectionConfirmationInvalid)
        ));
    }
}
