// @vitest-environment jsdom

import "@testing-library/jest-dom/vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import "../../shared/i18n";
import { NetworkQuickControls } from "./NetworkQuickControls";

const { setPolicyMock } = vi.hoisted(() => ({ setPolicyMock: vi.fn() }));

vi.mock("./useNetworkStatus", () => ({
  useNetworkStatus: () => ({
    status: {
      routing_policy: "smart",
      global_proxy_available: true,
    },
    loading: false,
    operation: null,
    errorCode: null,
    setPolicy: setPolicyMock,
  }),
}));

afterEach(() => {
  cleanup();
  setPolicyMock.mockClear();
});

describe("NetworkQuickControls", () => {
  it("keeps direct routing hidden and exposes exit speed tool without proxy chain", () => {
    const onOpenSpeed = vi.fn();
    render(<NetworkQuickControls onOpenSpeed={onOpenSpeed} />);

    expect(screen.getByRole("button", { name: "Smart routing" })).toBeVisible();
    expect(
      screen.getByRole("button", { name: "Follow profile" }),
    ).toBeVisible();
    expect(screen.getByRole("button", { name: "Global proxy" })).toBeVisible();
    expect(
      screen.queryByRole("button", { name: "Direct" }),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Proxy chain" }),
    ).not.toBeInTheDocument();

    const speed = screen.getByRole("button", { name: "Exit speed" });
    expect(speed.parentElement).toHaveClass("network-tool-actions");
    fireEvent.click(speed);
    expect(onOpenSpeed).toHaveBeenCalledOnce();
  });
});
