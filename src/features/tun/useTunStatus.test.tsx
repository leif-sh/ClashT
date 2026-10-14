// @vitest-environment jsdom

import { act, cleanup, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { TunStatus } from "../../shared/api/tun";
import { TunStatusProvider, useTunStatus } from "./useTunStatus";

const api = vi.hoisted(() => ({
  getTunStatus: vi.fn(),
  onTunStatusChanged: vi.fn(),
}));

vi.mock("../../shared/api/tun", () => ({
  disableTun: vi.fn(),
  enableTun: vi.fn(),
  getTunStatus: api.getTunStatus,
  onTunStatusChanged: api.onTunStatusChanged,
  repairTun: vi.fn(),
}));

const status = (phase: TunStatus["phase"]): TunStatus => ({
  component: phase === "running" ? "running" : "recovering",
  phase,
  service_version: "0.1.0-12",
  protocol_version: 1,
  strict_route: false,
  fallback_to_system_proxy: true,
  core_owner: "service",
  last_healthy_at: null,
  recovery_attempts: 0,
  routing_assets_version: "2026-08-06.0728",
});

beforeEach(() => {
  vi.useFakeTimers();
  api.onTunStatusChanged.mockResolvedValue(() => undefined);
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.clearAllMocks();
});

describe("useTunStatus", () => {
  it("refreshes transient recovery state until the running state is observed", async () => {
    api.getTunStatus
      .mockResolvedValueOnce(status("recovering"))
      .mockResolvedValue(status("running"));

    const { result } = renderHook(() => useTunStatus(), {
      wrapper: TunStatusProvider,
    });
    await act(async () => undefined);
    expect(result.current.status.phase).toBe("recovering");

    await act(async () => {
      await vi.advanceTimersByTimeAsync(1_000);
    });

    expect(result.current.status.phase).toBe("running");
    expect(api.getTunStatus).toHaveBeenCalledTimes(2);
  });
});
