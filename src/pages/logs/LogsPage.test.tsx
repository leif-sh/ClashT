// @vitest-environment jsdom
import "@testing-library/jest-dom/vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import "../../shared/i18n";
import { LogsPage } from "./LogsPage";
import type { CoreLogEntry } from "../../shared/api/monitoring";

const state = vi.hoisted(() => ({ logs: [] as CoreLogEntry[] }));
vi.mock("../../features/monitoring/useMonitoring", () => ({
  useMonitoring: () => ({
    logs: state.logs,
    status: { core_logs: "live" },
    errorCode: null,
  }),
}));
afterEach(cleanup);

describe("log display", () => {
  it("preserves pause, resume, clear and search while new entries arrive", () => {
    const entry = (
      sequence: number,
      message: string,
      observed_at = "2026-01-01T00:00:00Z",
    ): CoreLogEntry => ({
      session_id: "session",
      sequence,
      observed_at,
      level: "info",
      message,
    });
    state.logs = [entry(1, "first"), entry(2, "second")];
    const { rerender } = render(<LogsPage />);
    fireEvent.click(screen.getByRole("button", { name: "Pause scroll" }));
    state.logs = [...state.logs, entry(3, "third", "2099-01-01T00:00:00Z")];
    rerender(<LogsPage />);
    expect(screen.queryByText("third")).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Resume" }));
    expect(screen.getByText("third")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Clear view" }));
    expect(screen.queryByText("first")).not.toBeInTheDocument();
    state.logs = [...state.logs, entry(4, "fourth")];
    rerender(<LogsPage />);
    expect(screen.getByText("fourth")).toBeInTheDocument();
    fireEvent.change(screen.getByRole("textbox"), {
      target: { value: "FOUR" },
    });
    expect(screen.getByText("fourth")).toBeInTheDocument();
    expect(screen.queryByText("third")).not.toBeInTheDocument();
  });
});
