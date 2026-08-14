// @vitest-environment jsdom

import "@testing-library/jest-dom/vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import "../../shared/i18n";
import { CoreStatusCard } from "./CoreStatusCard";

const { refresh, run } = vi.hoisted(() => ({
  refresh: vi.fn(),
  run: vi.fn(),
}));

vi.mock("./useCoreStatus", () => ({
  useCoreStatus: () => ({
    status: { phase: "stopped", last_error: null, restart_attempts: 2 },
    error: null,
    loading: false,
    operation: null,
    refresh,
    run,
  }),
}));

afterEach(() => {
  cleanup();
  refresh.mockReset();
  run.mockReset();
});

describe("CoreStatusCard", () => {
  it("keeps lifecycle controls in the compact settings panel", () => {
    const { container } = render(<CoreStatusCard />);

    expect(screen.getByText("2")).toBeInTheDocument();
    expect(container.querySelector(".core-orb")).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Start core" }));
    fireEvent.click(screen.getByRole("button", { name: /Refresh/ }));
    expect(run).toHaveBeenCalledWith("start");
    expect(refresh).toHaveBeenCalledOnce();
  });
});
