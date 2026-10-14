import { useWindowVisible } from "../../shared/ui/WindowVisibilityProvider";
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
  const visible = useWindowVisible();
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
    if (!visible || stableStreams.length === 0) return;
    let disposed = false;
    let consumerId: string | null = null;
    let frame: number | null = null;
    let statusChanged = false;
    const liveTraffic: TrafficSample[] = [];
    const liveLogs: CoreLogEntry[] = [];
    let liveConnections: ConnectionSnapshot | null = null;
    let pendingLogs: CoreLogEntry[] = [];
    const unlisteners: (() => void)[] = [];
    const stopConsumer = (id: string) => {
      void stopMonitoring(id).catch(() => undefined);
    };
    const cleanup = () => {
      disposed = true;
      unlisteners.splice(0).forEach((unlisten) => unlisten());
      if (frame !== null) window.cancelAnimationFrame(frame);
      if (consumerId) {
        stopConsumer(consumerId);
        consumerId = null;
      }
    };
    const register = (subscription: Promise<() => void>) =>
      subscription.then((unlisten) => {
        if (disposed) unlisten();
        else unlisteners.push(unlisten);
      });
    const setup = async () => {
      try {
        const subscriptions = [
          register(
            onMonitoringStatus((next) => {
              if (!disposed) {
                statusChanged = true;
                setStatus(next);
              }
            }),
          ),
        ];
        if (stableStreams.includes("traffic"))
          subscriptions.push(
            register(
              onTrafficSample((sample) => {
                if (disposed) return;
                liveTraffic.push(sample);
                if (liveTraffic.length > 600) liveTraffic.shift();
                setTraffic((current) =>
                  mergeMonitoringEntries(current, [sample], 600),
                );
              }),
            ),
          );
        if (stableStreams.includes("connections"))
          subscriptions.push(
            register(
              onConnectionSnapshot((snapshot) => {
                if (disposed) return;
                if (newerEntry(snapshot, liveConnections))
                  liveConnections = snapshot;
                setConnections((current) =>
                  newerEntry(snapshot, current) ? snapshot : current,
                );
              }),
            ),
          );
        if (stableStreams.includes("core_logs"))
          subscriptions.push(
            register(
              onCoreLogBatch((batch) => {
                if (disposed) return;
                liveLogs.push(...batch.entries);
                if (liveLogs.length > 2000)
                  liveLogs.splice(0, liveLogs.length - 2000);
                pendingLogs.push(...batch.entries);
                if (pendingLogs.length > 2000)
                  pendingLogs = pendingLogs.slice(-2000);
                if (frame === null)
                  frame = window.requestAnimationFrame(() => {
                    frame = null;
                    const entries = pendingLogs;
                    pendingLogs = [];
                    if (!disposed)
                      setLogs((current) =>
                        mergeMonitoringEntries(current, entries, 2000),
                      );
                  });
              }),
            ),
          );
        await Promise.all(subscriptions);
        if (disposed) return;
        await Promise.all([
          getMonitoringStatus().then((next) => {
            if (!disposed && !statusChanged) setStatus(next);
          }),
          ...(stableStreams.includes("traffic")
            ? [
                getTrafficSnapshot().then((next) => {
                  if (!disposed)
                    setTraffic(mergeMonitoringEntries(next, liveTraffic, 600));
                }),
              ]
            : []),
          ...(stableStreams.includes("connections")
            ? [
                getConnectionSnapshot().then((next) => {
                  if (!disposed)
                    setConnections(
                      liveConnections &&
                        (!next || newerEntry(liveConnections, next))
                        ? liveConnections
                        : next,
                    );
                }),
              ]
            : []),
          ...(stableStreams.includes("core_logs")
            ? [
                getCoreLogSnapshot().then((next) => {
                  if (!disposed)
                    setLogs(mergeMonitoringEntries(next, liveLogs, 2000));
                }),
              ]
            : []),
        ]);
        if (disposed) return;
        const subscription = await startMonitoring(stableStreams);
        if (disposed) stopConsumer(subscription.consumer_id);
        else {
          consumerId = subscription.consumer_id;
          setErrorCode(null);
        }
      } catch (error) {
        if (!disposed) setErrorCode(normalizeCommandError(error).code);
        cleanup();
      }
    };
    void setup();
    return cleanup;
  }, [stableStreams, visible]);

  return { status, traffic, connections, logs, setLogs, errorCode };
}

// A live session replaces the old session; within it sequences are unique and ordered.
export function mergeMonitoringEntries<
  T extends { session_id: string; sequence: number; observed_at: string },
>(snapshot: T[], live: T[], limit: number): T[] {
  const latest = live.reduce<T | null>(
    (current, entry) => (newerEntry(entry, current) ? entry : current),
    null,
  );
  if (!latest) return snapshot.slice(-limit);
  const previous = snapshot.at(-1);
  if (
    previous &&
    previous.session_id !== latest.session_id &&
    !newerEntry(latest, previous)
  )
    return snapshot.slice(-limit);
  const entries = new Map<number, T>();
  for (const entry of [...snapshot, ...live]) {
    if (entry.session_id === latest.session_id)
      entries.set(entry.sequence, entry);
  }
  return [...entries.values()]
    .sort((a, b) => a.sequence - b.sequence)
    .slice(-limit);
}

function newerEntry(
  next: Pick<ConnectionSnapshot, "session_id" | "sequence" | "observed_at">,
  current: Pick<
    ConnectionSnapshot,
    "session_id" | "sequence" | "observed_at"
  > | null,
) {
  return (
    !current ||
    (next.session_id === current.session_id
      ? next.sequence >= current.sequence
      : Date.parse(next.observed_at) >= Date.parse(current.observed_at))
  );
}
