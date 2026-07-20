// @vitest-environment jsdom

import "@testing-library/jest-dom/vitest";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import "../../shared/i18n";
import { UpdateProvider } from "./UpdateProvider";
import { UpdatePanel } from "./UpdatePanel";
import type { UpdateService } from "./updateService";

afterEach(cleanup);

describe("UpdatePanel", () => {
  it("keeps download separate and renders release notes as plain text", async () => {
    const updater: UpdateService = {
      check: vi.fn().mockResolvedValue({
        version: "0.1.0-2",
        currentVersion: "0.1.0-1",
        date: "not-a-date",
        body: "<script>unsafe()</script>",
        bodyTruncated: false,
      }),
      download: vi.fn(async (onEvent) => {
        onEvent({ event: "Started", data: { contentLength: 20 } });
        onEvent({ event: "Progress", data: { chunkLength: 20 } });
        onEvent({ event: "Finished" });
      }),
      install: vi.fn(),
      dispose: vi.fn(),
    };
    render(
      <UpdateProvider service={updater} automaticCheck={false}>
        <UpdatePanel />
      </UpdateProvider>,
    );

    fireEvent.click(screen.getByRole("button", { name: "Check for updates" }));
    await screen.findByRole("button", { name: "Download update" });
    expect(screen.getByText("<script>unsafe()</script>")).toBeInTheDocument();
    expect(document.querySelector("script")).toBeNull();
    expect(document.querySelector("time")).toBeNull();
    expect(updater.install).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole("button", { name: "Download update" }));
    await waitFor(() =>
      expect(
        screen.getByRole("button", { name: "Install and restart" }),
      ).toBeInTheDocument(),
    );
    expect(updater.install).not.toHaveBeenCalled();
  });
});
