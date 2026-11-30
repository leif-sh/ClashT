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
import { TunExclusionsPanel } from "./TunExclusionsPanel";

const { invokeMock, openMock } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
  openMock: vi.fn(),
}));

vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: openMock }));

const empty = {
  revision: 4,
  active_in_tun: false,
  route_exclude_cidrs: [],
  process_direct_rules: [],
  warnings: [],
};

beforeEach(() => {
  invokeMock.mockReset();
  openMock.mockReset();
  vi.spyOn(window, "confirm").mockReturnValue(true);
  invokeMock.mockImplementation((command: string, payload?: unknown) => {
    if (command === "get_tun_exclusions") return Promise.resolve(empty);
    if (command === "apply_tun_exclusions") {
      const input = (payload as { input: typeof empty }).input;
      return Promise.resolve({ ...empty, ...input, revision: 5 });
    }
    return Promise.resolve(empty);
  });
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

describe("TunExclusionsPanel", () => {
  it("applies a preset and process name with explicit bypass confirmation", async () => {
    render(<TunExclusionsPanel />);
    fireEvent.click(await screen.findByRole("button", { name: "LAN" }));
    fireEvent.change(screen.getByPlaceholderText("example.exe"), {
      target: { value: "game.exe" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Add process name" }));
    fireEvent.click(screen.getByRole("button", { name: "Apply exclusions" }));

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("apply_tun_exclusions", {
        input: expect.objectContaining({
          revision: 4,
          confirmed: true,
          route_exclude_cidrs: [
            "10.0.0.0/8",
            "172.16.0.0/12",
            "192.168.0.0/16",
            "fc00::/7",
          ],
          process_direct_rules: [
            expect.objectContaining({ kind: "name", value: "game.exe" }),
          ],
        }),
      }),
    );
    expect(window.confirm).toHaveBeenCalledOnce();
  });

  it("keeps stored paths masked until a controlled reveal", async () => {
    invokeMock.mockImplementation((command: string) => {
      if (command === "get_tun_exclusions")
        return Promise.resolve({
          ...empty,
          active_in_tun: true,
          process_direct_rules: [
            {
              id: "89ade72a-795f-44c3-9536-2c0889e28f3c",
              enabled: true,
              kind: "path",
              display_value: "C:\\…\\game.exe",
              revealed: false,
            },
          ],
        });
      if (command === "reveal_tun_process_rule")
        return Promise.resolve({
          id: "89ade72a-795f-44c3-9536-2c0889e28f3c",
          value: "C:\\Games\\game.exe",
        });
      return Promise.resolve(empty);
    });
    render(<TunExclusionsPanel />);
    expect(await screen.findByText("C:\\…\\game.exe")).toBeInTheDocument();
    expect(screen.queryByText("C:\\Games\\game.exe")).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Reveal path" }));
    expect(await screen.findByText("C:\\Games\\game.exe")).toBeInTheDocument();
    expect(screen.getByText("Applying live in TUN")).toBeInTheDocument();
  });

  it("shows an error callout and refresh button when loading fails", async () => {
    invokeMock.mockRejectedValueOnce({
      code: "state_unavailable",
      message: "unavailable",
    });

    render(<TunExclusionsPanel />);
    expect(await screen.findByRole("alert")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Refresh status" }));
    expect(
      await screen.findByRole("button", { name: "LAN" }),
    ).toBeInTheDocument();
  });
});
