import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type MonitoringStream = "traffic" | "connections" | "core_logs";
export type StreamPhase =
  "idle" | "connecting" | "live" | "reconnecting" | "unavailable" | "failed";
export type CoreLogLevel = "debug" | "info" | "warning" | "error";

export interface MonitoringStatus {
  traffic: StreamPhase;
  connections: StreamPhase;
  core_logs: StreamPhase;
}
export interface ApplicationResourceSnapshot {
  observed_at: string;
  cpu_percent: number | null;
  memory_bytes: number;
  total_memory_bytes: number;
}
export interface TrafficSample {
  session_id: string;
  sequence: number;
  observed_at: string;
  upload_bytes_per_second: number;
  download_bytes_per_second: number;
  upload_total_bytes: number;
  download_total_bytes: number;
}
export interface ConnectionSummary {
  id: string;
  session_id: string;
  started_at: string | null;
  network: "tcp" | "udp" | "unknown";
  inbound_type: string;
  source: string;
  destination: string;
  host: string | null;
  process_name: string | null;
  rule: string | null;
  rule_payload: string | null;
  route_decision: RouteDecision;
  outbound: string | null;
  chains: string[];
  upload_bytes: number;
  download_bytes: number;
}
export type RouteDecision = "direct" | "proxy" | "reject" | "unknown";
export interface TrafficBucket {
  upload_bytes_per_second: number;
  download_bytes_per_second: number;
  upload_total_bytes: number;
  download_total_bytes: number;
  active_connections: number;
}
export interface RouteTraffic {
  session_id: string;
  observed_at: string;
  direct: TrafficBucket;
  proxy: TrafficBucket;
  reject: TrafficBucket;
  unknown: TrafficBucket;
}
export interface ConnectionSnapshot {
  session_id: string;
  sequence: number;
  observed_at: string;
  total_count: number;
  visible_count: number;
  truncated: boolean;
  route_traffic: RouteTraffic;
  connections: ConnectionSummary[];
}
export interface CoreLogEntry {
  session_id: string;
  sequence: number;
  observed_at: string;
  level: CoreLogLevel;
  message: string;
}
export interface CoreLogBatch {
  session_id: string;
  first_sequence: number;
  last_sequence: number;
  dropped_since_last_batch: number;
  entries: CoreLogEntry[];
}

export const getMonitoringStatus = () =>
  invoke<MonitoringStatus>("get_monitoring_status");
export const getApplicationResourceSnapshot = () =>
  invoke<ApplicationResourceSnapshot>("get_application_resource_snapshot");
export const startMonitoring = (streams: MonitoringStream[]) =>
  invoke<{ consumer_id: string }>("start_monitoring", { streams });
export const stopMonitoring = (consumerId: string) =>
  invoke<void>("stop_monitoring", { consumerId });
export const getTrafficSnapshot = () =>
  invoke<TrafficSample[]>("get_traffic_snapshot");
export const getConnectionSnapshot = () =>
  invoke<ConnectionSnapshot | null>("get_connection_snapshot");
export const getCoreLogSnapshot = () =>
  invoke<CoreLogEntry[]>("get_core_log_snapshot");
export const setCoreLogLevel = (level: CoreLogLevel) =>
  invoke<void>("set_core_log_level", { level });
export const closeConnection = (sessionId: string, connectionId: string) =>
  invoke<void>("close_connection", { sessionId, connectionId });
export const prepareCloseAllConnections = (sessionId: string) =>
  invoke<{
    confirmation_token: string;
    session_id: string;
    connection_count: number;
  }>("prepare_close_all_connections", { sessionId });
export const closeAllConnections = (
  sessionId: string,
  confirmationToken: string,
) => invoke<void>("close_all_connections", { sessionId, confirmationToken });

const on = <T>(
  event: string,
  handler: (payload: T) => void,
): Promise<UnlistenFn> => listen<T>(event, ({ payload }) => handler(payload));
export const onMonitoringStatus = (
  handler: (payload: MonitoringStatus) => void,
) => on("monitoring://status-changed", handler);
export const onTrafficSample = (handler: (payload: TrafficSample) => void) =>
  on("monitoring://traffic-sample", handler);
export const onConnectionSnapshot = (
  handler: (payload: ConnectionSnapshot) => void,
) => on("monitoring://connections-snapshot", handler);
export const onCoreLogBatch = (handler: (payload: CoreLogBatch) => void) =>
  on("monitoring://core-log-batch", handler);
