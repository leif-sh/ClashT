// @vitest-environment jsdom
import { act, cleanup, renderHook, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { mergeMonitoringEntries, useMonitoring } from "./useMonitoring";
import { WindowVisibilityProvider } from "../../shared/ui/WindowVisibilityProvider";
import type {
  ConnectionSnapshot,
  CoreLogBatch,
  CoreLogEntry,
} from "../../shared/api/monitoring";

const api = vi.hoisted(() => ({
  getMonitoringStatus: vi.fn(),
  getTrafficSnapshot: vi.fn(),
  getConnectionSnapshot: vi.fn(),
  getCoreLogSnapshot: vi.fn(),
  onMonitoringStatus: vi.fn(),
  onTrafficSample: vi.fn(),
  onConnectionSnapshot: vi.fn(),
  onCoreLogBatch: vi.fn(),
  startMonitoring: vi.fn(),
  stopMonitoring: vi.fn(),
}));
const windowApi = vi.hoisted(() => ({ invoke: vi.fn(), listen: vi.fn() }));
vi.mock("../../shared/api/monitoring", () => api);
vi.mock("@tauri-apps/api/core", () => ({
  invoke: windowApi.invoke,
  isTauri: () => true,
}));
vi.mock("@tauri-apps/api/event", () => ({ listen: windowApi.listen }));

const entry = (sequence: number, session = "a"): CoreLogEntry => ({
  session_id: session,
  sequence,
  observed_at: `2026-10-13T00:00:${String(sequence).padStart(2, "0")}Z`,
  level: "info",
  message: String(sequence),
});
beforeEach(() => {
  vi.resetAllMocks();
  for (const name of [
    "onMonitoringStatus",
    "onTrafficSample",
    "onConnectionSnapshot",
    "onCoreLogBatch",
  ] as const)
    api[name].mockResolvedValue(vi.fn());
  api.getMonitoringStatus.mockResolvedValue({
    traffic: "live",
    connections: "live",
    core_logs: "live",
  });
  api.getTrafficSnapshot.mockResolvedValue([]);
  api.getConnectionSnapshot.mockResolvedValue(null);
  api.getCoreLogSnapshot.mockResolvedValue([]);
  api.startMonitoring.mockResolvedValue({ consumer_id: "consumer" });
  api.stopMonitoring.mockResolvedValue(undefined);
  windowApi.invoke.mockResolvedValue(true);
  windowApi.listen.mockResolvedValue(vi.fn());
  vi.stubGlobal("requestAnimationFrame", (callback: FrameRequestCallback) =>
    window.setTimeout(() => callback(0), 16),
  );
  vi.stubGlobal("cancelAnimationFrame", (id: number) =>
    window.clearTimeout(id),
  );
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe("monitoring lifecycle", () => {
  it("keeps the newest connection event when older events precede a delayed snapshot", async () => {
    let complete!: (snapshot: ConnectionSnapshot) => void;
    let emit!: (snapshot: ConnectionSnapshot) => void;
    const bucket = {
      upload_bytes_per_second: 0,
      download_bytes_per_second: 0,
      upload_total_bytes: 0,
      download_total_bytes: 0,
      active_connections: 0,
    };
    const snapshot = (sequence: number): ConnectionSnapshot => ({
      session_id: "a",
      sequence,
      observed_at: entry(sequence).observed_at,
      total_count: sequence,
      visible_count: 0,
      truncated: false,
      connections: [],
      route_traffic: {
        session_id: "a",
        observed_at: entry(sequence).observed_at,
        direct: bucket,
        proxy: bucket,
        reject: bucket,
        unknown: bucket,
      },
    });
    api.onConnectionSnapshot.mockImplementation((handler) => {
      emit = handler;
      return Promise.resolve(vi.fn());
    });
    api.getConnectionSnapshot.mockReturnValue(
      new Promise((resolve) => {
        complete = resolve;
      }),
    );
    const { result } = renderHook(() => useMonitoring(["connections"]));
    await waitFor(() =>
      expect(api.getConnectionSnapshot).toHaveBeenCalledOnce(),
    );
    await act(async () => {
      emit(snapshot(3));
      emit(snapshot(2));
      complete(snapshot(1));
    });
    expect(result.current.connections?.sequence).toBe(3);
  });

  it("reads and subscribes only to requested streams", async () => {
    const { unmount } = renderHook(() => useMonitoring(["connections"]));
    await waitFor(() =>
      expect(api.startMonitoring).toHaveBeenCalledWith(["connections"]),
    );
    expect(api.getConnectionSnapshot).toHaveBeenCalledOnce();
    expect(api.getTrafficSnapshot).not.toHaveBeenCalled();
    expect(api.getCoreLogSnapshot).not.toHaveBeenCalled();
    expect(api.onTrafficSample).not.toHaveBeenCalled();
    expect(api.onCoreLogBatch).not.toHaveBeenCalled();
    unmount();
    expect(api.stopMonitoring).toHaveBeenCalledWith("consumer");
  });

  it("cleans up successful and late listeners when one registration fails", async () => {
    const stopStatus = vi.fn();
    const stopLate = vi.fn();
    let complete!: (stop: () => void) => void;
    api.onMonitoringStatus.mockResolvedValue(stopStatus);
    api.onConnectionSnapshot.mockReturnValue(
      new Promise((resolve) => {
        complete = resolve;
      }),
    );
    api.onTrafficSample.mockRejectedValue(new Error("failed"));
    const { result } = renderHook(() =>
      useMonitoring(["traffic", "connections"]),
    );
    await waitFor(() => expect(result.current.errorCode).not.toBeNull());
    expect(stopStatus).toHaveBeenCalledOnce();
    await act(async () => complete(stopLate));
    expect(stopLate).toHaveBeenCalledOnce();
    expect(api.startMonitoring).not.toHaveBeenCalled();
  });

  it("merges live log batches with an older snapshot without duplicates", async () => {
    let complete!: (entries: CoreLogEntry[]) => void;
    let emit!: (batch: CoreLogBatch) => void;
    api.onCoreLogBatch.mockImplementation((handler) => {
      emit = handler;
      return Promise.resolve(vi.fn());
    });
    api.getCoreLogSnapshot.mockReturnValue(
      new Promise((resolve) => {
        complete = resolve;
      }),
    );
    const { result } = renderHook(() => useMonitoring(["core_logs"]));
    await waitFor(() => expect(api.getCoreLogSnapshot).toHaveBeenCalledOnce());
    await act(async () => {
      emit({
        session_id: "a",
        first_sequence: 2,
        last_sequence: 3,
        dropped_since_last_batch: 0,
        entries: [entry(2), entry(3)],
      });
      complete([entry(1), entry(2)]);
    });
    await waitFor(() =>
      expect(result.current.logs.map((item) => item.sequence)).toEqual([
        1, 2, 3,
      ]),
    );
    await new Promise((resolve) => setTimeout(resolve, 25));
    expect(result.current.logs.map((item) => item.sequence)).toEqual([1, 2, 3]);
  });

  it("stops hidden consumers and refreshes snapshots after restoring", async () => {
    let visibility!: (event: { payload: boolean }) => void;
    windowApi.listen.mockImplementation((_event, handler) => {
      visibility = handler;
      return Promise.resolve(vi.fn());
    });
    renderHook(() => useMonitoring(["connections"]), {
      wrapper: WindowVisibilityProvider,
    });
    await waitFor(() => expect(api.startMonitoring).toHaveBeenCalledOnce());
    await act(async () => visibility({ payload: false }));
    expect(api.stopMonitoring).toHaveBeenCalledWith("consumer");
    await act(async () => visibility({ payload: true }));
    await waitFor(() => expect(api.startMonitoring).toHaveBeenCalledTimes(2));
    expect(api.getConnectionSnapshot).toHaveBeenCalledTimes(2);
  });

  it("stops a consumer whose creation finishes after unmount", async () => {
    let complete!: (value: { consumer_id: string }) => void;
    api.startMonitoring.mockReturnValue(
      new Promise((resolve) => {
        complete = resolve;
      }),
    );
    const { unmount } = renderHook(() => useMonitoring(["traffic"]));
    await waitFor(() => expect(api.startMonitoring).toHaveBeenCalledOnce());
    unmount();
    await act(async () => complete({ consumer_id: "late" }));
    expect(api.stopMonitoring).toHaveBeenCalledWith("late");
  });

  it("keeps the newest session and applies history bounds", () => {
    expect(mergeMonitoringEntries([entry(1)], [entry(2, "b")], 2000)).toEqual([
      entry(2, "b"),
    ]);
    expect(mergeMonitoringEntries([entry(1), entry(2)], [entry(3)], 2)).toEqual(
      [entry(2), entry(3)],
    );
  });

  it("does not resurrect an older session from a late event in the initial buffer", () => {
    expect(
      mergeMonitoringEntries([entry(1)], [entry(3, "b"), entry(2)], 2000),
    ).toEqual([entry(3, "b")]);
    expect(
      mergeMonitoringEntries([entry(1), entry(4)], [entry(2), entry(3)], 2000),
    ).toEqual([entry(1), entry(2), entry(3), entry(4)]);
  });
});
