import { useEffect, useMemo, useState } from "react";
import { normalizeCommandError } from "../../shared/api/errors";
import {
  getConnectionSnapshot,
  getCoreLogSnapshot,
  getMonitoringStatus,
  getTrafficSnapshot,
  onConnectionSnapshot,
  onCoreLogBatch,
  onMonitoringStatus,
  onTrafficSample,
  startMonitoring,
  stopMonitoring,
  type ConnectionSnapshot,
  type CoreLogEntry,
  type MonitoringStatus,
  type MonitoringStream,
  type TrafficSample,
} from "../../shared/api/monitoring";

const initialStatus: MonitoringStatus = {
  traffic: "idle",
  connections: "idle",
  core_logs: "idle",
};

export function useMonitoring(streams: MonitoringStream[]) {
  const streamKey = streams.slice().sort().join(",");
  const stableStreams = useMemo(
    () => streamKey.split(",").filter(Boolean) as MonitoringStream[],
    [streamKey],
  );
  const [status, setStatus] = useState(initialStatus);
  const [traffic, setTraffic] = useState<TrafficSample[]>([]);
  const [connections, setConnections] = useState<ConnectionSnapshot | null>(
    null,
  );
  const [logs, setLogs] = useState<CoreLogEntry[]>([]);
  const [errorCode, setErrorCode] = useState<string | null>(null);

  useEffect(() => {
    let disposed = false;
    let consumerId: string | null = null;
    const unlisteners: (() => void)[] = [];
    const newer = (observedAt: string, current?: string) =>
      !current || Date.parse(observedAt) >= Date.parse(current);
    const setup = async () => {
      try {
        const subscriptions = [
          await onMonitoringStatus(setStatus),
          await onTrafficSample((sample) =>
            setTraffic((current) => {
              if (!newer(sample.observed_at, current.at(-1)?.observed_at))
                return current;
              const next =
                current.at(-1)?.session_id === sample.session_id
                  ? [...current, sample]
                  : [sample];
              return next.slice(-600);
            }),
          ),
          await onConnectionSnapshot((snapshot) =>
            setConnections((current) =>
              newer(snapshot.observed_at, current?.observed_at)
                ? snapshot
                : current,
            ),
          ),
          await onCoreLogBatch((batch) =>
            setLogs((current) => {
              const next =
                current.at(-1)?.session_id === batch.session_id
                  ? [...current, ...batch.entries]
                  : batch.entries;
              return next.slice(-2000);
            }),
          ),
        ];
        if (disposed) subscriptions.forEach((unlisten) => unlisten());
        else unlisteners.push(...subscriptions);
        const snapshots = await Promise.all([
          getMonitoringStatus(),
          getTrafficSnapshot(),
          getConnectionSnapshot(),
          getCoreLogSnapshot(),
        ]);
        if (!disposed) {
          setStatus(snapshots[0]);
          setTraffic(snapshots[1]);
          setConnections(snapshots[2]);
          setLogs(snapshots[3]);
        }
        const subscription = await startMonitoring(stableStreams);
        if (disposed) await stopMonitoring(subscription.consumer_id);
        else consumerId = subscription.consumer_id;
        if (!disposed) setErrorCode(null);
      } catch (error) {
        if (!disposed) setErrorCode(normalizeCommandError(error).code);
      }
    };
    void setup();
    return () => {
      disposed = true;
      unlisteners.forEach((unlisten) => unlisten());
      if (consumerId) void stopMonitoring(consumerId);
    };
  }, [stableStreams]);

  return { status, traffic, connections, logs, setLogs, errorCode };
}
