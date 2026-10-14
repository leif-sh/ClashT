// @vitest-environment jsdom
import { act, cleanup, renderHook, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { CoreStatusProvider, useCoreStatus } from "./useCoreStatus";
import {
  NetworkStatusProvider,
  useNetworkStatus,
} from "../network/useNetworkStatus";
import { TunStatusProvider, useTunStatus } from "../tun/useTunStatus";
import { StrictMode, type PropsWithChildren } from "react";

const api = vi.hoisted(() => ({ invoke: vi.fn(), listen: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: api.invoke }));
vi.mock("@tauri-apps/api/event", () => ({ listen: api.listen }));

function Providers({ children }: PropsWithChildren) {
  return (
    <StrictMode>
      <NetworkStatusProvider>
        <TunStatusProvider>
          <CoreStatusProvider>{children}</CoreStatusProvider>
        </TunStatusProvider>
      </NetworkStatusProvider>
    </StrictMode>
  );
}
const statuses = {
  get_core_status: { phase: "stopped", last_error: null, restart_attempts: 0 },
  get_network_status: {
    routing_policy: "smart",
    system_proxy: { state: "disabled", enabled: false },
  },
  get_tun_status: { phase: "disabled", component: "ready" },
};
beforeEach(() => {
  vi.resetAllMocks();
  api.invoke.mockImplementation((command: keyof typeof statuses) =>
    Promise.resolve(statuses[command]),
  );
  api.listen.mockResolvedValue(vi.fn());
});
afterEach(cleanup);

describe("shared status providers", () => {
  it("shares state and one active subscription between consumers", async () => {
    const active = new Set<string>();
    api.listen.mockImplementation((event) => {
      expect(active.has(event)).toBe(false);
      active.add(event);
      return Promise.resolve(() => active.delete(event));
    });
    // StrictMode deliberately probes listener cleanup; check normal mounted ownership here.
    const wrapper = ({ children }: PropsWithChildren) => (
      <NetworkStatusProvider>
        <TunStatusProvider>
          <CoreStatusProvider>{children}</CoreStatusProvider>
        </TunStatusProvider>
      </NetworkStatusProvider>
    );
    const { result, unmount } = renderHook(
      () => ({
        network: [useNetworkStatus(), useNetworkStatus()],
        tun: [useTunStatus(), useTunStatus()],
        core: [useCoreStatus(), useCoreStatus()],
      }),
      { wrapper },
    );
    await waitFor(() => expect(result.current.core[0].loading).toBe(false));
    expect(result.current.network[0]).toBe(result.current.network[1]);
    expect(result.current.tun[0]).toBe(result.current.tun[1]);
    expect(result.current.core[0]).toBe(result.current.core[1]);
    expect(api.invoke).toHaveBeenCalledTimes(3);
    expect(active.size).toBe(5);
    unmount();
    await act(async () => undefined);
    expect(active.size).toBe(0);
  });

  it("does not apply a snapshot older than a core status event", async () => {
    let resolve!: (value: unknown) => void;
    let emit!: (event: { payload: unknown }) => void;
    api.invoke.mockImplementation((command: keyof typeof statuses) =>
      command === "get_core_status"
        ? new Promise((done) => {
            resolve = done;
          })
        : Promise.resolve(statuses[command]),
    );
    api.listen.mockImplementation((event, handler) => {
      if (event === "core://status-changed") emit = handler;
      return Promise.resolve(vi.fn());
    });
    const { result } = renderHook(() => useCoreStatus(), {
      wrapper: CoreStatusProvider,
    });
    await waitFor(() =>
      expect(api.invoke).toHaveBeenCalledWith("get_core_status"),
    );
    await act(async () => {
      emit({ payload: { ...statuses.get_core_status, phase: "running" } });
      resolve(statuses.get_core_status);
    });
    expect(result.current.status.phase).toBe("running");
  });

  it("cleans up StrictMode probes and retains the final state", async () => {
    const stop = vi.fn();
    api.listen.mockResolvedValue(stop);
    const { result, unmount } = renderHook(() => useCoreStatus(), {
      wrapper: Providers,
      reactStrictMode: true,
    });
    await waitFor(() => expect(result.current.loading).toBe(false));
    expect(result.current.status.phase).toBe("stopped");
    expect(stop).toHaveBeenCalled();
    unmount();
    await act(async () => undefined);
    expect(stop).toHaveBeenCalledTimes(api.listen.mock.calls.length);
  });
});
