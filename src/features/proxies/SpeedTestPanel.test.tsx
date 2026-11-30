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
import { SpeedTestPanel } from "./SpeedTestPanel";

const { invokeMock, listenMock } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
  listenMock: vi.fn(),
}));

vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));
vi.mock("@tauri-apps/api/event", () => ({ listen: listenMock }));

const profileId = "11111111-1111-4111-8111-111111111111";

beforeEach(() => {
  invokeMock.mockReset();
  listenMock.mockReset();
  vi.spyOn(window, "confirm").mockReturnValue(true);
  listenMock.mockResolvedValue(vi.fn());
  invokeMock.mockImplementation((command: string, payload?: unknown) => {
    if (command === "get_speed_test_status") return Promise.resolve(null);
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

describe("SpeedTestPanel", () => {
  it("requires confirmation and sends an explicit bounded download request", async () => {
    render(
      <SpeedTestPanel
        profileId={profileId}
        currentExit="Exit B"
        coreRunning
        onBack={vi.fn()}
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
