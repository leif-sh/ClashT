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
  it("keeps direct routing hidden and exposes subdued secondary tools", () => {
    const onOpenChain = vi.fn();
    const onOpenSpeed = vi.fn();
    render(
      <NetworkQuickControls
        onOpenChain={onOpenChain}
        onOpenSpeed={onOpenSpeed}
      />,
    );

    expect(screen.getByRole("button", { name: "Smart routing" })).toBeVisible();
    expect(
      screen.getByRole("button", { name: "Follow profile" }),
    ).toBeVisible();
    expect(screen.getByRole("button", { name: "Global proxy" })).toBeVisible();
    expect(
      screen.queryByRole("button", { name: "Direct" }),
    ).not.toBeInTheDocument();

    const chain = screen.getByRole("button", { name: "Proxy chain" });
    const speed = screen.getByRole("button", { name: "Exit speed" });
    expect(chain.parentElement).toHaveClass("network-tool-actions");
    fireEvent.click(chain);
    fireEvent.click(speed);
    expect(onOpenChain).toHaveBeenCalledOnce();
    expect(onOpenSpeed).toHaveBeenCalledOnce();
  });
});
