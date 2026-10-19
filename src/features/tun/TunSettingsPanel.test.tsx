import { TunStatusProvider } from "./useTunStatus";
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
import type { TunStatus } from "../../shared/api/tun";
import { TunSettingsPanel } from "./TunSettingsPanel";
import { SettingsSection } from "../../pages/settings/SettingsSection";

const { invokeMock, listenMock } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
  listenMock: vi.fn().mockResolvedValue(vi.fn()),
}));

vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));
vi.mock("@tauri-apps/api/event", () => ({ listen: listenMock }));

const ready: TunStatus = {
  component: "ready",
  phase: "disabled",
  service_version: "0.1.0-1",
  protocol_version: 1,
  strict_route: false,
  fallback_to_system_proxy: true,
  core_owner: "local",
  last_healthy_at: null,
  recovery_attempts: 0,
  routing_assets_version: "2026-08-06.0728",
};

beforeEach(() => {
  invokeMock.mockReset();
  listenMock.mockClear();
  invokeMock.mockImplementation((command: string) => {
    if (command === "get_tun_status") return Promise.resolve(ready);
    if (command === "enable_tun") {
      return Promise.resolve({
        phase: "enabled",
        enabled_intent: true,
        recovery_required: false,
      });
    }
    return Promise.resolve();
  });
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe("TunSettingsPanel", () => {
  it("enables directly and reflects the returned running state", async () => {
    render(
      <TunStatusProvider>
        <TunSettingsPanel />
      </TunStatusProvider>,
    );
    fireEvent.click(await screen.findByRole("button", { name: "Enable TUN" }));

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("enable_tun", {
        input: {
          confirmed: true,
          fallback_to_system_proxy: true,
          strict_route: false,
        },
      }),
    );
    expect(
      screen.queryByRole("heading", {
        name: "Enable privileged traffic capture?",
      }),
    ).not.toBeInTheDocument();
    expect(
      await screen.findByRole("button", { name: "Disable TUN" }),
    ).toBeEnabled();
    expect(screen.getByText("Windows service")).toBeInTheDocument();
  });

  it("locks controls and gives installer repair guidance for damaged components", async () => {
    invokeMock.mockImplementation((command: string) => {
      if (command === "get_tun_status") {
        return Promise.resolve({ ...ready, component: "install_corrupt" });
      }
      return Promise.resolve();
    });
    render(
      <TunStatusProvider>
        <TunSettingsPanel />
      </TunStatusProvider>,
    );

    expect(
      await screen.findByText("The privileged component is unavailable"),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Enable TUN" }),
    ).not.toBeInTheDocument();
    expect(screen.getByText(/original installer/)).toBeInTheDocument();
  });

  it("exposes bounded recovery actions and invokes authenticated repair", async () => {
    vi.stubGlobal("matchMedia", vi.fn().mockReturnValue({ matches: true }));
    invokeMock.mockImplementation((command: string) => {
      if (command === "get_tun_status") {
        return Promise.resolve({
          ...ready,
          component: "repair_required",
          phase: "recovery_required",
          core_owner: "service",
          recovery_attempts: 3,
        });
      }
      return Promise.resolve();
    });
    const { container } = render(
      <TunStatusProvider>
        <TunSettingsPanel />
        <SettingsSection title="Diagnostics" description="Export bundle">
          <section id="diagnostic-export">Export bundle</section>
        </SettingsSection>
      </TunStatusProvider>,
    );
    const panel = container.querySelector("#diagnostic-export")!;
    const scrollIntoView = vi.fn();
    panel.scrollIntoView = scrollIntoView;
    fireEvent.click(
      await screen.findByRole("button", { name: "View diagnostics" }),
    );
    expect(panel.closest("details")).toHaveAttribute("open");
    expect(scrollIntoView).toHaveBeenCalledWith({
      behavior: "instant",
      block: "start",
    });
    vi.mocked(window.matchMedia).mockReturnValue({
      matches: false,
    } as MediaQueryList);
    const animations: {
      cancel: ReturnType<typeof vi.fn>;
      onfinish: (() => void) | null;
    }[] = [];
    Object.defineProperty(panel.parentElement, "animate", {
      value: () => {
        const animation = {
          cancel: vi.fn(),
          onfinish: null as (() => void) | null,
        };
        animations.push(animation);
        return animation;
      },
    });
    fireEvent.click(panel.closest("details")!.querySelector("summary")!);
    expect(panel.closest("details")).toHaveAttribute("data-closing");
    fireEvent.click(screen.getByRole("button", { name: "View diagnostics" }));
    expect(animations[0].cancel).toHaveBeenCalledOnce();
    animations[0].onfinish?.();
    animations[1].onfinish?.();
    expect(panel.closest("details")).toHaveAttribute("open");
    expect(panel.closest("details")).not.toHaveAttribute("data-closing");

    fireEvent.click(screen.getByRole("button", { name: "Repair and restore" }));
    await waitFor(() => expect(invokeMock).toHaveBeenCalledWith("repair_tun"));
    expect(screen.getByText("Recovery attempts: 3")).toBeInTheDocument();
  });

  it("shows real owner state and locks disable while recovering", async () => {
    invokeMock.mockImplementation((command: string) => {
      if (command === "get_tun_status") {
        return Promise.resolve({
          ...ready,
          component: "recovering",
          phase: "recovering",
          core_owner: "service",
          recovery_attempts: 2,
        });
      }
      return Promise.resolve();
    });
    render(
      <TunStatusProvider>
        <TunSettingsPanel />
      </TunStatusProvider>,
    );

    expect(await screen.findByText("Windows service")).toBeInTheDocument();
    expect(screen.getByText(/retry at most three times/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Disable TUN" })).toBeDisabled();
  });

  it("allows an explicit disable only after the service reports running", async () => {
    invokeMock.mockImplementation((command: string) => {
      if (command === "get_tun_status") {
        return Promise.resolve({
          ...ready,
          component: "running",
          phase: "running",
          core_owner: "service",
        });
      }
      return Promise.resolve();
    });
    render(
      <TunStatusProvider>
        <TunSettingsPanel />
      </TunStatusProvider>,
    );

    const disable = await screen.findByRole("button", { name: "Disable TUN" });
    expect(disable).toBeEnabled();
    fireEvent.click(disable);
    await waitFor(() => expect(invokeMock).toHaveBeenCalledWith("disable_tun"));
  });

  it("shows a version repair path without offering enable", async () => {
    invokeMock.mockImplementation((command: string) => {
      if (command === "get_tun_status") {
        return Promise.resolve({
          ...ready,
          component: "version_mismatch",
          service_version: "0.0.0",
        });
      }
      return Promise.resolve();
    });
    render(
      <TunStatusProvider>
        <TunSettingsPanel />
      </TunStatusProvider>,
    );

    expect(
      await screen.findByText("Client and service versions do not match"),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Enable TUN" }),
    ).not.toBeInTheDocument();
  });

  it("shows routing data as waiting while TUN is off", async () => {
    render(
      <TunStatusProvider>
        <TunSettingsPanel />
      </TunStatusProvider>,
    );

    expect(await screen.findByText("Routing data")).toBeInTheDocument();
    expect(screen.getByText("Waiting for TUN")).toBeInTheDocument();
    expect(screen.getByText("Rule data 2026-08-06.0728")).toBeInTheDocument();
  });

  it("shows routing data as enabled only when TUN is running", async () => {
    invokeMock.mockImplementation((command: string) => {
      if (command === "get_tun_status") {
        return Promise.resolve({
          ...ready,
          component: "running",
          phase: "running",
          core_owner: "service",
        });
      }
      return Promise.resolve();
    });
    render(
      <TunStatusProvider>
        <TunSettingsPanel />
      </TunStatusProvider>,
    );

    expect(await screen.findByText("Routing data")).toBeInTheDocument();
    expect(screen.getByText("Enabled")).toBeInTheDocument();
  });

  it("locks TUN when fixed routing data is unavailable", async () => {
    invokeMock.mockImplementation((command: string) => {
      if (command === "get_tun_status") {
        return Promise.resolve({
          ...ready,
          component: "routing_assets_invalid",
          routing_assets_version: null,
        });
      }
      return Promise.resolve();
    });
    render(
      <TunStatusProvider>
        <TunSettingsPanel />
      </TunStatusProvider>,
    );

    expect(
      await screen.findByText("Domestic direct rule data is unavailable"),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Enable TUN" }),
    ).not.toBeInTheDocument();
    expect(screen.getByText(/original installer/)).toBeInTheDocument();
  });
});
