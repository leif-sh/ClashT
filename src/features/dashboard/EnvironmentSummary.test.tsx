// @vitest-environment jsdom

import "@testing-library/jest-dom/vitest";
import { cleanup, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import "../../shared/i18n";
import type { AppInfo } from "../../shared/api/app";
import { EnvironmentSummary } from "./EnvironmentSummary";

afterEach(cleanup);

const appInfo: AppInfo = {
  name: "clashT",
  version: "0.1.0-11",
  stage: "stage_6",
  core_installed: true,
  core_version: "v1.19.27",
  system: {
    name: "windows",
    version: "Windows 11 10.0.26100",
    architecture: "x86_64",
  },
  controller_secret_ready: true,
};

describe("EnvironmentSummary", () => {
  it("shows locked core and native system information", async () => {
    render(
      <EnvironmentSummary
        coreStatus={{ phase: "running", last_error: null, restart_attempts: 0 }}
        readInfo={vi.fn().mockResolvedValue(appInfo)}
      />,
    );

    expect(await screen.findByText("v1.19.27")).toBeInTheDocument();
    expect(screen.getByText("Windows 11 10.0.26100")).toBeInTheDocument();
    expect(screen.getByText(/x86_64/)).toBeInTheDocument();
    expect(screen.getByText("Running")).toBeInTheDocument();
  });

  it("shows an explicit unavailable state when app information fails", async () => {
    render(
      <EnvironmentSummary
        coreStatus={{ phase: "stopped", last_error: null, restart_attempts: 0 }}
        readInfo={vi.fn().mockRejectedValue(new Error("unavailable"))}
      />,
    );

    await waitFor(() =>
      expect(screen.getAllByText("Unavailable")).toHaveLength(3),
    );
  });
});
