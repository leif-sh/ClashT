// @vitest-environment jsdom
import { act, cleanup, renderHook, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { useProxyCatalog } from "./useProxyCatalog";
import type { DelayFinished, DelayProgress } from "../../shared/api/proxy";

const api = vi.hoisted(() => ({
  getProxyCatalog: vi.fn(),
  onProxyCatalogChanged: vi.fn(),
  onDelayProgress: vi.fn(),
  onDelayFinished: vi.fn(),
  startDelayTest: vi.fn(),
}));
vi.mock("../../shared/api/proxy", () => ({
  ...api,
  cancelDelayTest: vi.fn(),
  selectProxy: vi.fn(),
  testProxyDelay: vi.fn(),
}));
let frame: FrameRequestCallback | undefined;
beforeEach(() => {
  vi.resetAllMocks();
  frame = undefined;
  api.getProxyCatalog.mockResolvedValue({
    profile_id: "profile",
    groups: [],
    core_running: true,
  });
  api.onProxyCatalogChanged.mockResolvedValue(vi.fn());
  api.onDelayProgress.mockResolvedValue(vi.fn());
  api.onDelayFinished.mockResolvedValue(vi.fn());
  api.startDelayTest.mockResolvedValue({ job_id: "job", total: 2000 });
  vi.stubGlobal("requestAnimationFrame", (callback: FrameRequestCallback) => {
    frame = callback;
    return 1;
  });
  vi.stubGlobal("cancelAnimationFrame", vi.fn());
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe("delay progress batching", () => {
  it("keeps results from a fast group test started while listeners register", async () => {
    let registerProgress!: (unlisten: () => void) => void;
    const registration = new Promise<() => void>((resolve) => {
      registerProgress = resolve;
    });
    let emit: ((progress: DelayProgress) => void) | undefined;
    let finish!: (event: DelayFinished) => void;
    api.onDelayProgress.mockImplementation(async (handler) => {
      const unlisten = await registration;
      emit = handler;
      return unlisten;
    });
    api.onDelayFinished.mockImplementation((handler) => {
      finish = handler;
      return Promise.resolve(vi.fn());
    });
    const job = { job_id: "quick", profile_id: "profile", total: 1 };
    api.startDelayTest.mockImplementation(async () => {
      emit?.({
        ...job,
        node: "Node A",
        completed: 1,
        status: "available",
        delay_ms: 42,
        error_code: null,
      });
      finish({ ...job, completed: 1, started: 1, status: "completed" });
      return job;
    });

    const { result } = renderHook(() => useProxyCatalog());
    await waitFor(() => expect(result.current.loading).toBe(false));
    await act(async () => {
      const start = result.current.startBatch("Group");
      await Promise.resolve();
      registerProgress(vi.fn());
      await start;
    });

    expect(api.startDelayTest).toHaveBeenCalledWith("profile", "Group");
    expect(result.current.delayResults["Node A"]?.delay_ms).toBe(42);
    expect(result.current.activeJob).toBeNull();
  });

  it("retains all 2000 results and flushes the final frame on completion", async () => {
    let emit!: (progress: DelayProgress) => void;
    let finish!: (event: DelayFinished) => void;
    api.onDelayProgress.mockImplementation((handler) => {
      emit = handler;
      return Promise.resolve(vi.fn());
    });
    api.onDelayFinished.mockImplementation((handler) => {
      finish = handler;
      return Promise.resolve(vi.fn());
    });
    const { result } = renderHook(() => useProxyCatalog());
    await waitFor(() => expect(result.current.loading).toBe(false));
    await act(() => result.current.startBatch(null));
    act(() => {
      for (let i = 0; i < 2000; i++)
        emit({
          job_id: "job",
          profile_id: "profile",
          node: String(i),
          completed: i + 1,
          total: 2000,
          status: "available",
          delay_ms: i,
          error_code: null,
        });
    });
    expect(Object.keys(result.current.delayResults)).toHaveLength(0);
    expect(frame).toBeDefined();
    await act(async () =>
      finish({
        job_id: "job",
        profile_id: "profile",
        completed: 2000,
        total: 2000,
        status: "completed",
        started: 2000,
      }),
    );
    expect(Object.keys(result.current.delayResults)).toHaveLength(2000);
    expect(result.current.delayResults["1999"].delay_ms).toBe(1999);
    expect(result.current.activeJob).toBeNull();
  });

  it("cancels pending frames on unmount", async () => {
    let emit!: (progress: DelayProgress) => void;
    api.onDelayProgress.mockImplementation((handler) => {
      emit = handler;
      return Promise.resolve(vi.fn());
    });
    const { unmount } = renderHook(() => useProxyCatalog());
    await act(async () => undefined);
    act(() =>
      emit({
        job_id: "job",
        profile_id: "profile",
        node: "node",
        completed: 1,
        total: 1,
        status: "available",
        delay_ms: 10,
        error_code: null,
      }),
    );
    unmount();
    expect(window.cancelAnimationFrame).toHaveBeenCalledWith(1);
  });
});
