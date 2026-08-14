// @vitest-environment jsdom

import "@testing-library/jest-dom/vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import "../../shared/i18n";
import { ProxiesPage } from "./ProxiesPage";

vi.mock("../../features/proxies/useProxyCatalog", () => ({
  useProxyCatalog: () => ({
    catalog: null,
    loading: false,
    errorCode: null,
    operation: null,
    activeJob: null,
    delayResults: {},
    refresh: vi.fn(),
    select: vi.fn(),
    testOne: vi.fn(),
    startBatch: vi.fn(),
    cancelBatch: vi.fn(),
  }),
}));

vi.mock("../../features/network/NetworkQuickControls", () => ({
  NetworkQuickControls: ({
    onOpenChain,
    onOpenSpeed,
  }: {
    onOpenChain: () => void;
    onOpenSpeed: () => void;
  }) => (
    <section aria-label="Runtime policy">
      <button onClick={onOpenChain}>Proxy chain</button>
      <button onClick={onOpenSpeed}>Exit speed</button>
    </section>
  ),
}));

vi.mock("../../features/proxies/ChainAndSpeedPanel", () => ({
  ChainAndSpeedPanel: ({
    onBack,
    view,
  }: {
    onBack: () => void;
    view: "chain" | "speed";
  }) => (
    <section aria-label={`${view} tool`}>
      <button onClick={onBack}>Back to node catalog</button>
    </section>
  ),
}));

afterEach(cleanup);

describe("ProxiesPage", () => {
  it("keeps tools secondary to the runtime policy and node catalog", () => {
    render(<ProxiesPage />);

    expect(screen.getByLabelText("Runtime policy")).toBeVisible();
    expect(screen.getByText("Node catalog")).toBeVisible();
    expect(screen.queryByLabelText("chain tool")).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Refresh" }),
    ).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Proxy chain" }));
    expect(screen.getByLabelText("chain tool")).toBeVisible();
    expect(screen.queryByText("Node catalog")).not.toBeInTheDocument();

    fireEvent.click(
      screen.getByRole("button", { name: "Back to node catalog" }),
    );
    fireEvent.click(screen.getByRole("button", { name: "Exit speed" }));
    expect(screen.getByLabelText("speed tool")).toBeVisible();
  });
});
