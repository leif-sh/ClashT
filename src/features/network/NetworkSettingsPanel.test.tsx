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
  it("shows four routing choices and disables global proxy without an outbound", async () => {
    render(<NetworkSettingsPanel />);

    expect(
      await screen.findByRole("radio", { name: /Smart routing/ }),
    ).toBeChecked();
    expect(screen.getByRole("radio", { name: /Follow profile/ })).toBeEnabled();
    expect(screen.getByRole("radio", { name: /Global proxy/ })).toBeDisabled();
    expect(screen.getByRole("radio", { name: /Direct/ })).toBeEnabled();
  });

  it("keeps the confirmed policy when the backend rejects a switch", async () => {
    invokeMock.mockImplementation((command: string) => {
      if (command === "get_network_status") return Promise.resolve(smart);
      if (command === "set_routing_policy") {
        return Promise.reject({
          code: "invalid_network_settings",
          message: "rejected",
        });
      }
      return Promise.resolve(smart);
    });
    render(<NetworkSettingsPanel />);
    const direct = await screen.findByRole("radio", { name: /Direct/ });

    fireEvent.click(direct);

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("set_routing_policy", {
        input: { routing_policy: "direct" },
      }),
    );
    expect(screen.getByRole("radio", { name: /Smart routing/ })).toBeChecked();
    expect(direct).not.toBeChecked();
  });
});
