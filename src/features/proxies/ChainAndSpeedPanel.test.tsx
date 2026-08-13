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
import { ChainAndSpeedPanel } from "./ChainAndSpeedPanel";

const { invokeMock, listenMock } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
  listenMock: vi.fn(),
}));

vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));
vi.mock("@tauri-apps/api/event", () => ({ listen: listenMock }));

const profileId = "11111111-1111-4111-8111-111111111111";
const chainId = "22222222-2222-4222-8222-222222222222";
const candidates = [
  {
    stable_id: "dialer-id",
    source_id: "inline",
    name: "Dialer A",
    proxy_type: "ss",
    kind: "node",
    dialer_supported: true,
    exit_supported: true,
  },
  {
    stable_id: "exit-id",
    source_id: "inline",
    name: "Exit B",
    proxy_type: "trojan",
    kind: "node",
    dialer_supported: true,
    exit_supported: true,
  },
];
const definition = {
  schema_version: 1,
  revision: 3,
  id: chainId,
  name: "Work route",
  enabled: true,
  profile_id: profileId,
  dialer: {
    profile_id: profileId,
    source_id: "inline",
    stable_id: "dialer-id",
    name: "Dialer A",
    kind: "node",
  },
  exit: {
    profile_id: profileId,
    source_id: "inline",
    stable_id: "exit-id",
    name: "Exit B",
    kind: "node",
  },
};
const state = { revision: 7, definitions: [definition], candidates };

beforeEach(() => {
  invokeMock.mockReset();
  listenMock.mockReset();
  vi.spyOn(window, "confirm").mockReturnValue(true);
  listenMock.mockResolvedValue(vi.fn());
  invokeMock.mockImplementation((command: string, payload?: unknown) => {
    if (command === "get_chain_definitions") return Promise.resolve(state);
    if (command === "get_speed_test_status") return Promise.resolve(null);
    if (command === "apply_chain_definition") return Promise.resolve(state);
    if (command === "start_download_speed_test") {
      return Promise.resolve({
        job_id: "33333333-3333-4333-8333-333333333333",
        kind: "download",
        phase: "starting",
        elapsed_ms: 0,
        transferred_bytes: 0,
        bytes_per_second: null,
        error_code: null,
      });
    }
    return Promise.resolve(payload);
  });
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

describe("ChainAndSpeedPanel", () => {
  it("shows the explicit hop direction and reapplies the saved definition", async () => {
    render(
      <ChainAndSpeedPanel
        profileId={profileId}
        currentExit="Exit B"
        coreRunning
        onBack={vi.fn()}
        view="chain"
      />,
    );

    expect(
      await screen.findByText(/Public destinations see Exit B/),
    ).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Apply chain" }));

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("apply_chain_definition", {
        input: {
          expected_revision: 7,
          definition: expect.objectContaining({
            id: chainId,
            revision: 4,
            enabled: true,
            dialer: expect.objectContaining({ stable_id: "dialer-id" }),
            exit: expect.objectContaining({ stable_id: "exit-id" }),
          }),
        },
      }),
    );
  });

  it("requires confirmation and sends an explicit bounded download request", async () => {
    render(
      <ChainAndSpeedPanel
        profileId={profileId}
        currentExit="Exit B"
        coreRunning
        onBack={vi.fn()}
        view="speed"
      />,
    );

    fireEvent.click(
      await screen.findByRole("button", { name: "Start download test" }),
    );

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("start_download_speed_test", {
        input: {
          profile_id: profileId,
          url: "https://speed.cloudflare.com/__down?bytes=20971520",
          max_bytes: 5 * 1024 * 1024,
          confirmed: true,
        },
      }),
    );
    expect(window.confirm).toHaveBeenCalledOnce();
  });
});
