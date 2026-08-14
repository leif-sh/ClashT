// @vitest-environment jsdom

import "@testing-library/jest-dom/vitest";
import { cleanup, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import "../../shared/i18n";
import { ApplicationResourceSummary } from "./ApplicationResourceSummary";

afterEach(cleanup);

describe("ApplicationResourceSummary", () => {
  it("shows real process resource values returned by the backend", async () => {
    const readSnapshot = vi.fn().mockResolvedValue({
      observed_at: "2026-08-10T10:00:00Z",
      cpu_percent: 12.345,
      memory_percent: 58,
    });

    render(<ApplicationResourceSummary readSnapshot={readSnapshot} />);

    expect(screen.getAllByText("Measuring")).toHaveLength(2);
    await waitFor(() => expect(screen.getByText("12.3%")).toBeInTheDocument());
    expect(
      screen
        .getByLabelText("CPU usage: 12.3%")
        .style.getPropertyValue("--resource-percent"),
    ).toBe("12.345");
    expect(screen.getByText("58.0%")).toBeInTheDocument();
    expect(
      screen
        .getByLabelText("Memory usage: 58.0%")
        .style.getPropertyValue("--resource-percent"),
    ).toBe("58");
    expect(screen.getAllByText("Live")).toHaveLength(2);
  });

  it("shows an explicit unavailable state when sampling fails", async () => {
    const readSnapshot = vi.fn().mockRejectedValue(new Error("unavailable"));
    render(<ApplicationResourceSummary readSnapshot={readSnapshot} />);

    await waitFor(() =>
      expect(screen.getAllByText("Unavailable")).toHaveLength(2),
    );
    expect(screen.getAllByText("—")).toHaveLength(2);
  });
});
