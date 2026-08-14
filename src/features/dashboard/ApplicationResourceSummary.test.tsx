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
      memory_bytes: 128 * 1024 * 1024,
      total_memory_bytes: 16 * 1024 * 1024 * 1024,
    });

    render(<ApplicationResourceSummary readSnapshot={readSnapshot} />);

    expect(screen.getAllByText("Measuring")).toHaveLength(2);
    await waitFor(() => expect(screen.getByText("12.3%")).toBeInTheDocument());
    expect(screen.getByText("128.0 MiB")).toBeInTheDocument();
    expect(
      screen
        .getByLabelText("Memory usage: 128.0 MiB")
        .style.getPropertyValue("--resource-percent"),
    ).toBe("0.78125");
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
