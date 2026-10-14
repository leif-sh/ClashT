// @vitest-environment jsdom

import "@testing-library/jest-dom/vitest";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import "../../shared/i18n";
import type { NetworkStatus } from "../../shared/api/network";
import { NetworkStatusProvider } from "./useNetworkStatus";
import { NetworkSettingsPanel } from "./NetworkSettingsPanel";

const { invokeMock, listenMock } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
  listenMock: vi.fn().mockResolvedValue(vi.fn()),
}));

vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));
vi.mock("@tauri-apps/api/event", () => ({ listen: listenMock }));

const smart: NetworkStatus = {
  routing_policy: "smart",
  effective_core_mode: "rule",
  global_proxy_available: false,
  allow_lan: false,
  bypass: ["localhost"],
  system_proxy: { state: "disabled", enabled: false },
};

beforeEach(() => {
  invokeMock.mockReset();
  listenMock.mockClear();
  invokeMock.mockImplementation((command: string) => {
    if (command === "get_network_status") return Promise.resolve(smart);
    return Promise.resolve(smart);
  });
});

afterEach(cleanup);

describe("NetworkSettingsPanel", () => {
  it("manages the system proxy from settings", async () => {
    invokeMock.mockImplementation((command: string) => {
      if (command === "get_network_status") return Promise.resolve(smart);
      if (command === "enable_system_proxy") {
        return Promise.resolve({ state: "managed", enabled: true });
      }
      return Promise.resolve(smart);
    });
    const { container } = render(
      <NetworkStatusProvider>
        <NetworkSettingsPanel />
      </NetworkStatusProvider>,
    );

    fireEvent.click(
      await screen.findByRole("switch", { name: "Enable system proxy" }),
    );

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("enable_system_proxy"),
    );
    expect(
      screen.getByRole("switch", { name: "Restore system proxy" }),
    ).toBeChecked();
    expect(
      container.querySelector(
        ".network-settings > .panel-heading > .status-pill",
      ),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("radio", { name: /Smart routing/ }),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("radio", { name: /Direct/ }),
    ).not.toBeInTheDocument();
  });

  it("shows a predicted route without treating it as an observed connection", async () => {
    invokeMock.mockImplementation((command: string) => {
      if (command === "get_network_status") return Promise.resolve(smart);
      if (command === "check_routing_rule") {
        return Promise.resolve({
          target_kind: "domain",
          rule: "DOMAIN-SUFFIX",
          rule_payload: "example.com",
          route_decision: "proxy",
          outbound: "Proxy",
          predicted: true,
        });
      }
      return Promise.resolve(smart);
    });
    render(
      <NetworkStatusProvider>
        <NetworkSettingsPanel />
      </NetworkStatusProvider>,
    );
    const target = await screen.findByLabelText("Domain or IP");

    fireEvent.change(target, { target: { value: "www.example.com" } });
    fireEvent.click(screen.getByRole("button", { name: "Check rule" }));

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("check_routing_rule", {
        input: { target: "www.example.com" },
      }),
    );
    expect(await screen.findByText("PROXY")).toBeVisible();
    expect(screen.getByText("example.com")).toBeVisible();
    expect(screen.getByText(/prediction/i)).toBeVisible();
  });

  it("shows the verified routing version and invokes the fixed update command", async () => {
    const routingStatus = {
      active_version: "2026-08-07.0100",
      bundled_version: "2026-08-06.0728",
      previous_version: "2026-08-06.0728",
      last_checked_at: "2026-08-07T01:00:00Z",
      next_check_at: "2026-08-14T01:00:00Z",
      update_state: "idle",
      last_error: null,
      last_rollback_succeeded: null,
    };
    invokeMock.mockImplementation((command: string) => {
      if (command === "get_network_status") return Promise.resolve(smart);
      if (command === "get_routing_asset_status") {
        return Promise.resolve(routingStatus);
      }
      if (command === "check_routing_asset_update") {
        return Promise.resolve({ ...routingStatus, update_state: "success" });
      }
      return Promise.resolve(smart);
    });
    render(
      <NetworkStatusProvider>
        <NetworkSettingsPanel />
      </NetworkStatusProvider>,
    );

    expect(await screen.findByText("2026-08-07.0100")).toBeVisible();
    fireEvent.click(
      screen.getByRole("button", { name: "Check for rule update" }),
    );

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("check_routing_asset_update"),
    );
  });
});
